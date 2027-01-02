# MoonPub 工程经验库

这份文档是 MoonPub 已解决问题的长期、可检索记录。

它服务两件事：开发前先检查是否已有结论，避免重复踩坑；对外写文章时只引用已验证的真实问题和取舍。它不记录 token、二维码、账号、私人文章、照片或完整日志。

## 使用规则

开始排障前，先按关键词搜索本文档和 `AGENTS.md`。问题修复并验证后，只要符合任一条件，就必须新增或更新一条记录：

- 影响真实用户路径、数据安全、隐私或发布结果。
- 根因不是一眼可见，未来很可能再次出现。
- 修复引入了新的边界、命令、配置约定或回归测试。

每条记录至少保留：现象和影响范围、已确认根因、最终修复、防复发约束、可公开复核的证据，以及可选的文章角度。修复尚未验证时，应放在 issue、PR 或临时排障记录中，不能写成这里的既定结论。

## 高优先级经验

### 2027-01-02 教训写进了文档检查表却没进门禁：kuaishou-package 话题上限还是 10，同样的坑下次照踩

**现象：** 2027-01-01 快手 4 个话题被打回的教训当天就写进了错误清单和工程教训，但复查代码发现 `kuaishou-package` 的 `MAX_TAGS` 仍是 10，「源 caption 自带话题行 + `--tags` 叠加」也没有任何检查——把文档里的检查表删了重犯的拦截不存在，错误会原样复现。

**根因：** 把「写进文档」当成了「优化完善」。文档检查表依赖执行时有人读、有人记得、有人核对，而打包/发布命令是自动执行的；两者可靠性差一个量级。教训固化的终点是**代码硬门禁**（超限直接 Err），文档只是它的说明书。

**修复：** 新增共享判据 `src/tag_budget.rs`（hashtag 提取兼容 `#tag` 与 `#tag#`、去重、超限点名报错）；快手（上限 3，真机校准）、抖音（5）、B 站（10）三平台打包器与发布侧共 6 处接入，全部对「正文自带话题 + `--tags` 叠加」后的**最终全文**计数——只数拼接前的 `--tags` 拦不住叠加这个真实翻车机制。

**防复发：** 每条「犯错必固化」教训落三问：写文档了吗？进代码门禁了吗？门禁有回归测试吗？三问不全 yes 就不算固化完成。平台真机校准出的上限数字（如快手 3）当天就要改掉代码里的暂定常量，不能只改文档。

**证据：** 修复前 `kuaishou_package.rs` `MAX_TAGS=10`；修复后 6 处接入 + `tag_budget` 单测 + `package_all` 叠加场景回归 + B 站发布侧贴线/超线测试，3580 lib tests 全绿。

### 2027-01-02 发布防重只在带 `--article` 时生效：第二次手动发布绕过台账，同一号发出两条重复

**现象：** 元旦照片文发抖音时，第一次走 `publish-all`（带统一台账）已提交，第二次手动 `douyin-publish` 想给另一账号发，两个账号却都恢复了同一个 `douyin-session.json`，且第二次没带 `--article`，结果同一抖音号发出两条重复「元旦」（15:45 / 15:48）。同日快手前两轮填表点发布被平台打回（话题标签超上限 4），回执停在 `unverified`，也一度被当成已发出。

**根因：** 重复拦截只挂在 `--article` 通往统一台账的那条路径上，裸跑 `douyin-publish` 不查台账；`publish_action` 状态机发布后没有推进写回，已标记态的门也拦不住新进程。`unverified` 回执语义是「没拿到明确成功标志」，当小问题忽略等于把失败当成功。多账号场景下会话文件是单槽的，profile 目录切换不能证明会话已换号。

**修复：** 第二次发布的两条按用户决定保留不删；第二账号先归档旧 `douyin-session.json` / profile 再扫码重登才真正分开。快手改用去掉话题行的文案 + 3 个话题（`#跑步 #夜跑 #元旦`）重建后，作品管理页出现 reviewing 的作品才确认发出。

**防复发：** 任何平台发布命令必须带 `--article` 接统一台账（防重唯一入口）；发布前查台账与平台同名作品；发布后必须拿到明确成功标志（作品管理页可见 / 发表记录 / 链接可开），`unverified` 一律视为未发出并重查。多账号发布先归档旧登录态再登新号，并验证会话文件确实不同。各平台话题上限入打包检查（快手 ≤3，文案尾行 hashtag 与 `--tags` 会叠加）。

**证据：** `packages/douyin/publish-log/05_verify_content.png` 内容管理页 15:45/15:48 两条重复均 reviewing；快手 `03_after_publish_click.png` 红条「内容发布失败：话题标签数量超过上限：4」，重发后 `05_verify_content.png` 显示「共 1 个作品」审核中。完整错误清单见 `writing/operations/2027-01-02-发布错误清单与防复发规则.md`。

### 2027-01-02 改渲染代码后增量编译缓存不出新样式：先用最小样例验证二进制里真有新产物

**现象：** `render_h3` 从粉底色块改成居中细线后重新 `cargo build` + `moonpub render`，输出仍是旧样式；`strings` 里新旧字符串都在，一度以为还有别处藏着旧模板。最后 `touch src/markdown/plain.rs` 强制重编才生效。

**根因：** 改动落在库 crate（`plain.rs`）里，`cargo build --bin moonpub` 的增量缓存没有把新代码链进二进制（改动被识别为无变化），旧字符串来自链接进来的旧对象文件。

**修复：** `touch` 改动的源文件强制重编，用 `/tmp` 最小 markdown 样例渲染确认新样式进了产物，再渲染正式文章。

**防复发：** 改渲染/样式代码后，先用最小样例验证产物里是新样式（`grep` 新样式字符串或截图），再批量渲染正式内容；不要拿「命令跑成功」当「新代码生效」。验证二进制内容用 `rg -a -c <新样式串> target/debug/moonpub`。

**证据：** 重编后 `/tmp/h3test2.html` 的 `<h3>` 为 `text-align:center;margin:2.4em...` 新样式；元旦文章 `index.html` 含 5 处新样式、0 处 `#f7ebe8`。

### 2027-01-02 封面写死「读书笔记」：cover_tag 没接进老模板，等于替作者给内容定性

**现象：** 《生活不是一场闲时游戏》用 `cover_style: ink` 出封面，封面顶部出现「读书笔记」——那只是用户随手收集的一句话，不一定是读书笔记。查代码：`cover_tag` 对 Ink / Gradient / Sunset / Literary / Dark / Clean / Warm / Forest 这八个模板不生效（只有 geek-black / blueprint / ai-lab 接了 tag），模板自带写死小标；`:::cover` 正文块同样写死 `READING · NOTES`。

**根因：** `generate_cover_html` 把这些样式的 renderer 只传 title/subtitle/author，`tag` 参数根本没进函数，模板里 `<div class="tag">…</div>` 是硬编码字符串。默认值因此成了替内容定性的类目标签，与「封面分类小标来自 cover_tag」的约定相反；只有作者在封面预览里肉眼核对才可能发现。

**修复：** 八个老模板的 renderer 增加 `tag: Option<&str>`，统一走 `tag_html()`：Some 渲染传入文字，None 不输出 `.tag` 节点（默认留空）；`generate_cover_html` 把解析好的 `tag` 全部传入；`markdown/blocks.rs::render_cover`（`:::cover`）新增可选 `tag` 属性，不写不显示。`dark_cover_contains_title` 改为断言无 tag 时不出标签，新增 `legacy_styles_only_render_a_tag_from_cover_tag` 覆盖八个样式「无 tag 不出、旧写死文字消失、有 tag 渲染传入值」。

**防复发：** 模板/卡片里凡是给内容贴类目的小标，只能来自 `cover_tag`（frontmatter 或 `[brand]`），不得写死；没给就不渲染。新增封面样式时复用同一份 `tag_html()`。

**证据：** `cargo nextest run` 4072 passed / 2 skipped；`./scripts/check-clean.sh` 4638 个生产函数、28 笔在册；`./scripts/check-invariants.sh` 90 条对齐；`cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings` 干净。

### 2027-01-01 给 tag 上跑的 release 流程挂 workflow_run，成功也一条 run 不触发

**现象：** v0.4.80 走 2026-12-31 新加的自动发版链：合并 release PR → `release-please.yml` 的 `publish-draft` job 发布 draft 并 `gh workflow run release.yml --ref v0.4.80` → release run `53088227177` 8 个 job 全 success、11 个资产发布完成（04:46:53Z）。但 `release-asset-smoke.yml` 的「已发布资产对账」一条 run 都没起：等了 4 分钟查 `/actions/runs` 与 workflow runs 都为空，只能手动 `gh workflow run release-asset-smoke.yml -f tag=v0.4.80`（run `53090702435` success，三层输出齐全）。也就是说 `#763` 里「release 成功后由 `workflow_run` 自动接上对账」这条机制从未生效。

**根因：** `workflow_run` 只对**分支 ref** 的 run 生效，不认 tag ref。`publish-draft` 用 `gh workflow run release.yml --ref v0.4.80` 派发的是 tag，所以这次 run 的 ref 是 `refs/tags/v0.4.80`，release 成功也不会触发任何 `workflow_run` 消费者。之前按「PR 分支 → workflow_run 后处理」的经验类推到 tag 上，没验证过。

**修复：** 不再用 `workflow_run`。在 `release.yml` 的 `release` job（`needs: build`，资产上传步骤 `softprops/action-gh-release` 之后）新增 `Dispatch published-asset smoke` 步骤，用 `gh workflow run release-asset-smoke.yml -f tag=${RELEASE_TAG}` 显式派发（`RELEASE_TAG` 取自 `github.ref_name`）；该 job 单独声明 `permissions: contents: write, actions: write`。GITHUB_TOKEN 触发 `workflow_dispatch` 是允许的，`publish-draft` 派发 `release.yml` 已经是同一招。`release-asset-smoke.yml` 删掉 `workflow_run` 触发器、`if:` 与 `RUN_TAG` 解包，保留 `workflow_dispatch` 与 `release: published` 兜底。`tests/release_auto_publish_contract.rs` 的旧断言（要求存在 `workflow_run:`）改为钉「release job 在资产上传之后派发 smoke + smoke 里不能出现 workflow_run」。

**防复发：** 任何「A workflow 成功后自动接 B」的接线，先确认 A 的触发事件与 run 所在 ref：tag（`--ref vX.Y.Z` / push tag）上的 run 不会被 `workflow_run` 看到，只能由 A 自己 `gh workflow run B`（或把 B 做成可复用 workflow 用 `uses:` 调用）或改成在分支 ref 上触发。接线合入后必须在**下一次真实运行**里看到 B 的 run 记录，不能只看「B 文件里写着 workflow_run」或单测绿——`#763` 就是契约测试绿、真实 v0.4.80 才露馅。

**证据：** v0.4.80 release run `53088227177`（success，04:46:53Z 完成）后 `gh api .../actions/workflows/release-asset-smoke.yml/runs` 仍只有历史 `workflow_dispatch` 记录；手动派发 `53090702435` success，日志含 `SELFTEST OK：13 个场景全过` / `moonpub 0.4.80` + `rendered` / `[release-smoke] OK：11 个资产齐全且 sha256 一致、--version 输出与 tag v0.4.80 一致`。修复后的自动派发需在下一版（0.4.81+）真实发版时复核。

### 2026-12-27 只读选题清单必须展示观察到的事实，并给每条启发式贴标签

**现象：** 只打印一串排序标题的选题摘要，容易让人把标题相似度或推断出的写法当成事实；若实现时顺手写文件、调 AI 或预测平台表现，就违背了「只读摘要」的边界。

**根因：** 本地趋势样本与 Inbox 笔记的字段参差不齐（缺 `views`、基线、`url`、互动数），一旦把缺失当 0 参加打分，输出就会变成没有依据的推荐；没有来源定位和启发式标注，更会破坏「证据优先、人类判断」的纪律。

**修复：** 新增 `src/radar/digest.rs` 与 `RadarCommand::Digest`，接线为 `radar digest [--platform] [--keyword] [--top]`。只读取 `.moonpub/trends.jsonl`（复用 `load_all_samples`）、`Inbox/**/*.md` 与 `Articles/drafts`、`Articles/ready` 的标题；互动分、浏览、爆发倍率只在对应字段存在时给出，并附 `source` 与具体定位。缺互动字段时明写「不作为推荐依据」；写法提示与重复/相关线索明确标为本地标题词启发式。目录深度与文件数设上限；不加载配置、不联网、不调 AI、不写文件、不生成草稿或推送。

**防复发：** 任何生成候选的命令都要在同一屏里把「观察到的事实」与「推断」分开，缺失指标绝不当 0 推荐，在人工明确选择候选前保持零副作用。

**证据：** 单测覆盖启发式助手确定性、带来源与重复线索的证据化候选、过滤/去重计数、空状态以及运行前后目录条目不变；CLI 测试覆盖开关顺序、默认值、非法 `--top` 与多余路径。全量数字/覆盖见 `PROGRESS.md` 与 `evidence.json`。操作记录 `writing/operations/2026-12-27-只读选题候选清单.md`。

### 2026-12-27 草稿处理元数据应写进 frontmatter，不引入数据库

**现象：** Inbox 元数据（`source`、`external_id`、`source_title`、`source_url`、`original_file`）原本留在 Inbox 文件里，但 `draft-from-inbox` 生成草稿时没有带过去；于是明明来自可追溯飞书妙记或照片 Inbox 的草稿，`draft-audit` 仍报 `source_provenance` warn。同时没有处理记录能说明草稿由哪个 Inbox、经哪个动作产生。

**根因：** `draft_from_inbox` 只把 `mark_ai_generated(&article)` 传给 `write_or_update_article_file`。模型回复不知道 Inbox 文件的 frontmatter；而另建状态库又会破坏「本地 Markdown 是唯一正文资产」的模型。

**修复：** 新增 `src/draft_provenance.rs::attach_inbox_provenance`，在 `mark_ai_generated` 与落盘之间调用：写入 `draft_from`（相对 `articles_dir` 的 `/` 分隔路径）与 `draft_action: draft-from-inbox`，再复制 Inbox 确实存在、草稿尚未声明的来源定位键（`source`、`source_title`、`external_id`、`source_url`、`original_file`、`captured_at`、`minute_token`）。标量限长 240 字符、拒绝控制字符、对 YAML 易歧义值加引号，Inbox 专有的 `status` / `created` / `type` 不复制；`suggest::frontmatter_fields` 与 `set_frontmatter_scalars` 提升为 `pub(crate)` 共享助手，避免再抄第三套解析。

**防复发：** 溯源必须由掌握源到草稿转换的命令主动附加，不能指望模型输出；只复制实际观察到的值、不覆盖作者已有声明，并把记录放在同一份 Markdown 里，让 `draft-audit`、`--suggest`、`apply-suggestion` 无需数据库即可沿用。

**证据：** 单测覆盖定位键与处理动作传递、已有字段不覆盖、无 frontmatter 与不安全标量加引号，以及 `draft_from_inbox` → `run_draft_audit`（`source_provenance: pass`）→ `write_suggestion` → `apply_suggestion --confirm` 完整链路保留溯源并写入 `ai_reviewed: true`。全量数字/覆盖见 `PROGRESS.md` 与 `evidence.json`。操作记录 `writing/operations/2026-12-27-草稿处理元数据.md`。

### 2026-12-27 可审查 AI 建议稿：不覆盖作者原文，回写必须校验指纹并显式确认

**现象：** `polish` / `expand` 收到 AI 回复后直接 `fs::write` 回原文章，一次糟糕或截断的改写就可能毁掉作者 Markdown。若建议稿没有来源与原文指纹，过期建议也能覆盖后来的人工修改；把 `ai_reviewed` 写成程序给出的结论同样不诚实。

**根因：** AI 通道只返回文本，不返回可审查的决定。没有独立产物、统一 diff 与基线指纹校验，「先审后写」只是口头约定；而给 CLI 加 `--suggest` 又容易破坏既有「未知开关优先于缺路径」的解析契约。

**修复：** 新增 `src/suggest.rs` 与 `src/ai_workflow.rs` 的 `polish_article_suggest` / `expand_article_suggest`（复用完全相同的提示与通道）。`--suggest` 写 `<stem>.suggestion.md`（`ai_generated: true` + `suggestion_for` / `suggestion_action` / 原文 SHA-256 `suggestion_base_hash`）与 `<stem>.suggestion.diff`（确定性 LCS 统一 diff，3 行上下文；超过 1500 行退成整文件替换清单）；写之前先检查两个目标都不存在，第二个写失败时回滚第一个。`apply-suggestion <suggestion.md>` 校验 frontmatter 元数据、拒绝路径穿越与畸形哈希、核对目标原文 SHA-256，没有 `--confirm` 时纯只读；`--confirm` 才在指纹匹配时写回审阅后的正文（去掉三条建议元数据键）并写入 `ai_reviewed: true` 作为这次显式人工确认的声明，建议稿与 diff 保留作证据。`path_and_suggest_flag` 保住解析器错误优先级；错误复用 `ExtractFailed`，43 条错误码注册表不动。

**防复发：** 任何可能修改作者文件的 AI 动作都必须先产出带基线指纹的独立可 diff 产物，回写同时要求指纹匹配与单独显式确认；绝不宣称程序写入的 `ai_reviewed` 证明事实或合规。每新增一个 `Command` 变体都要同步帮助注册表、四份用户命令清单、`has_structured_json_output`、`SUBCOMMAND_JSON_COMMANDS`、CLI 解析测试、总览行数上限与形态债账本。

**证据：** 单测覆盖统一 diff hunk 与计数、frontmatter 键替换/剥离、生成建议稿不碰原文、已有产物拒绝、只读预览、指纹不匹配 fail-closed、路径穿越拒绝，以及 `polish` / `expand` 两条工作流集成；CLI golden 覆盖 `--suggest` 前后位置、尾随 `--json` 与 `apply-suggestion --confirm`。全量数字/覆盖见 `PROGRESS.md` 与 `evidence.json`。操作记录 `writing/operations/2026-12-27-可审查建议稿与diff.md`。

**边界：** `--suggest` 仍需 AI API key；diff 是基于行的 LCS（1500 行上限），不做语义 diff 或事实核查；不自动发表、不删除建议稿；平台 AI 声明与发布前手机预览人工确认仍不可省；release-please PR #606 与并行会话未触碰。

### 2026-12-27 公开网页阅读器：先审许可证，非 HTTP scheme 触网前拒绝，残缺 HTML 不猜正文

**现象：** 给 `moonpub fetch` 补普通公开网页正文提取时，有三类坑会在真实用户路径上放大：① 上游仓库 GitHub 元数据写着 Apache-2.0，于是想当然搬代码，忽略仓库实际 `LICENSE` 的附加条款；② 沿用「没写 scheme 就补 `https://`」的直觉，会把 `mailto:a@b.com`、`tel:123`、`javascript:alert(1)` 伪造成 host，或把合法的 `host:port` 拒之门外；③ 超过 8 MiB 被截断的响应、非 UTF-8 二进制（PDF/图片）、非 HTML 与纯 JS 渲染页面若不前置失败，解析器会安静输出空正文或乱码；此外 `nav` / `sidebar` / `footer` / 隐藏元素混入正文、标题与正文第一句重复，都会让提取结果不可用。

**根因：** 开源标注与仓库 `LICENSE` 文件可能不一致，GitHub 元数据只反映标签；URL 规范化若只找 `:` 而不校验 scheme 形状与 `host:port` 形态，就会造出不存在的域；HTML 提取器默认输入是完整 UTF-8 HTML，而 HTTP 响应边界并不保证这两点；噪声判据若用子串或只看 class 片段，容易把 `has-sidebar` 这类容器标签误判成噪声整块丢弃；标题去重若用前缀/包含匹配，会误删「标题开头 + 正文」的第一句。

**修复：** ① 先读 `LICENSE` 原文（本例为修改版 Apache-2.0「GitCoffee Open Source License」，含多租户运营、前端标识与贡献者授权附加条款），结论写进 `docs/POSTBOT_REFERENCE_ZH.md`，只吸收高层思想，用 Rust clean-room 独立实现 `src/web_reader.rs` 与 `src/fetch.rs` 的 Web 分支。② `url_util::normalize_http_url` 只允许 http/https；只有 `head` 含 `.` 或为 `localhost`、且 `:` 后以数字开头的 `host:port` 才按裸地址补 `https://`，其余显式 scheme 原样解析后校验。③ `fetch_web` 复用 `http_client::fetch_with_ua`（8 MiB 上限、统一超时与代理），在 `truncated`、`from_utf8` 失败、HTML 无可解析 Element/无正文时分别报错，不基于残缺内容提取；不发送 Cookie，不登录、不执行 JS、不绕付费墙/验证码/反爬。④ `web_reader` 用轻量 tokenizer + DOM arena（深度上限 256 / 节点上限 200k）容错未闭合与错位标签；跳过 `script` / `style` / `nav` / `header` / `footer` / `aside` / `form` 与 `hidden` / `aria-hidden` / `display:none` / 噪声 class/id，对含 `has`/`with`/`no` 的组合名豁免；候选容器按文本长度减链接密度加语义 class / `article` / `main` 加分；标题只在首行与标题规范化后相等（ASCII 忽略大小写）时剥除；实体单次解码并保留未知实体原文。

**防复发：** 吸收外部开源项目先核对 `LICENSE` 正文与仓库元数据是否一致，不一致以 `LICENSE` 为准，并在参考文档和 PR 描述写明「不可复制」边界；URL 入口用表驱动接受/拒绝测试锁住；网络响应先过完整性/编码/类型边界再进解析器；解析器保留深嵌套/未闭合标签/空页面/标题前缀不误删等负向测试；「不带 Cookie」用本地 `TcpListener` mock 断言请求头与路径，而不是靠读代码自证；外部参考不复用其源码、提示词、模板与资产。

**证据：** `docs/POSTBOT_REFERENCE_ZH.md` §2 许可证审计与 §3 仓库架构核对；`docs/REFERENCES.md` 吸收记录；`src/url_util.rs::normalize_http_url_accepts_only_http_and_https`；`src/web_reader.rs` 7 条单测（正文/噪音剔除、标题作者回退、换行/列表/隐藏节点、实体单次解码、深嵌套容错、非 HTML/空页拒绝、标题前缀不误删）；`src/fetch.rs` 3 条本地 TCP mock 测试（路径与无 Cookie、二进制/非 UTF-8/非 HTML 拒绝、HTTP 错误透出）；定向 `fetch | web_reader | url_util` 26/26 通过。全量数字与覆盖见 `PROGRESS.md` 与 `evidence.json`。操作记录 `writing/operations/2026-12-27-PostBot智能阅读器.md`。

**边界：** 只处理公开 http/https HTML，不提取图片/音视频，不做浏览器渲染；纯 JS 单页应用、需要登录或付费墙后的页面、多文章列表页的选主仍可能失败或只选中一块；不改微信 Chrome 路径与 X/Twitter 错误文案；不发版、不碰 release-please PR #606 与并行分支。

### 2026-12-27 只读 `draft-audit`：复用 preflight 检查、把 `ai_reviewed` 当人工声明、保持零副作用

**现象：** 增加只读草稿自检（按 `docs/GOINK_REFERENCE_ZH.md` §3）时，容易把 `preflight` 整套检查重写一遍、把程序根本验证不了的「AI 已复核」说成事实结论，或新增命令后忘了同步帮助总览上限与四份面向用户的命令清单。

**根因：** MoonPub 已有确定性门禁覆盖 HTML、draft.json、封面、渲染溯源、排版审计、`copy_risk` 与 `ai_flavor`（都在 `preflight` 里）。真正新的问题只有两个：草稿是否保留了可追溯的 Inbox 来源（frontmatter 里的 `source` 加定位字段），以及 `ai_generated: true` 的草稿是否已有人工复核标记。再实现一套产物检查会与真实门禁漂移；把布尔字段说成「事实/合规已验证」则是不诚实的。

**修复：** ① 新增 `src/draft_audit.rs`，只读文章 Markdown 与 `preflight_article_with`（离线选项），只挑七个既有检查 id（`html` / `draft_json` / `cover` / `artifact_provenance` / `layout_audit` / `copy_risk` / `ai_flavor`）复用，不重写逻辑。② `source_provenance` 仅在 `source` 同时带至少一个定位字段（`external_id` / `source_title` / `source_url` / `original_file`，与 `InboxMetadata` 同源）时 pass；只有来源标签或全无时 warn，并明说手写原创可忽略此建议。③ `ai_rewrite_review` 对 `ai_generated: true` 缺 `ai_reviewed: true` 报 warn，两者都齐报 pass，只有 `ai_reviewed` 而无 `ai_generated` 报不一致 warn；帮助与文档明确 `ai_reviewed: true` 只是作者人工声明、不是程序对事实或合规的背书，平台 AI 声明与手机预览人工确认仍不可省。④ 命令经 `run_draft_audit_command` 分发，不加载配置、不写文件、不调 AI/网络/微信 API/浏览器；`draft-audit/v1` JSON 带 `readonly: true`，建议性报告始终退出 0。⑤ 同步 `src/help.rs` 总览上限（110→111 并注明 `draft-audit`）、`README*.md`、`docs/COMMANDS*.md`、参考文档与 `clean.toml`（`app::run` 514→517、`parse_command` 232→235，均说明为一行式命令分发臂）。

**防复发：** 新增与既有门禁重叠的命令时，直接复用既有检查结果而不是复制逻辑；新检查用独立 id，并给来源/复核标记诚实的语义（来源为建议性 warn，复核为人工声明）。每增加一个 `Command` 变体，都要同步帮助注册表、四份用户命令清单、`has_structured_json_output`、CLI 解析测试、总览行数上限，以及 `run` / `parse_command` 增长时的形态债说明。

**证据：** 单测覆盖「未确认 AI 改写 + 无来源」「已追溯且已复核」「只有来源标签」「无 `ai_generated` 却写 `ai_reviewed`」、真值解析与 JSON/文本输出；定向 `draft_audit` + `help` + `parse_command` + `doc_version_contract` 测试 60/60 通过。真实 CLI 在合成文章上确认来源/复核两栏状态切换、复用 preflight 检查，且运行前后文件列表不变（只读）。全量数字/覆盖以 `PROGRESS.md` 与 `evidence.json` 为准。操作记录 `writing/operations/2026-12-27-只读草稿自检.md`。

**边界：** 纯本地只读自检——不读写配置、不调 AI、不联网、不调微信 API、不开浏览器、不发表；绝不宣称内容已做事实核查或合规审查；release-please PR #606 与并行会话未触碰。

### 2026-12-27 写作提示词的钩子角度：写成可选且逐类带事实约束，不变成配额

**现象：** 往 `PRE_WRITE_BRIEF` 补六个开头钩子切入角度（数字开场 / 反常识 / 个人转变 / 权威引用 / 承认失误 / 未来冲击）时，很容易写成「每次都要挑一个」的配额，或顺手带进编造的数字、引语、经历，甚至把未经核实的平台效果说法塞进本来已明确「不许编造平台数据」的提示段（既有测试 `brief_forbids_invented_platform_data` 会盯住这类字面串）。

**根因：** 钩子角度清单只是可选的观察视角，但每一类在素材不足时各有失效方式：数字诱造指标，权威诱造引语，个人转变与承认失误诱造经历/黑历史，未来冲击诱造时间表与算法结论。只列角度名不列边界，等于把这些失效点交给模型自觉。

**修复：** 在 `src/ai_brief.rs::PRE_WRITE_BRIEF` 追加第 8 条：最多从六类里挑与素材相符的 1–2 类试写，明写「不是必填」、素材撑不起就用平实陈述句；逐类给事实约束——数字须来自素材原文或可核对本地数据，反常识与个人转变只写真实经历，权威引用必须给出素材内实际出处，承认失误只写真实记录的失败，未来冲击只描述已知事实的直接后果、不编时间表/百分比/平台算法结论；同时禁「总是 / 你一定 / 的真相」等空壳句式与引流/导流/诱导分享/高危广告法措辞，并指向发布前 `copy_risk` / `diversion` 门禁。`ai_brief` 保持零依赖纯文本模块，不新增 AI 调用。

**防复发：** 从外部参考吸收写作框架时，把「可选」与「以素材为据」直接写进提示正文并逐类约束，同时用单测钉住角度清单、非配额措辞与门禁引用；保留既有「不编造平台数据」断言（包括提示里禁止出现的字面数字），防止后续改动回退。提示层措辞不替代确定性发布门禁。

**证据：** 新增单测 `brief_offers_six_fact_constrained_hook_angles` 覆盖六类角度、非配额措辞、逐类事实约束与 `copy_risk` / `diversion` 引用，既有 `ai_brief` 测试继续通过。全量数字/覆盖以 `PROGRESS.md` 与 `evidence.json` 为准。操作记录 `writing/operations/2026-12-27-写作提示词钩子角度.md`。

**边界：** 只改提示文本——不新增命令、不调 AI、不改 `write` / `draft-from-inbox` 的文件处理，不宣称任何角度能提升流量，不改 release-please PR #606 与并行会话。

### 2026-12-27 低粉爆文对标排名：缺数据不当 0、只复算本地样本、给旧 JSONL 加可选字段不破兼容

**现象：** 给 `moonpub radar` 加 `lowfans` 低粉爆文排名时有四个坑：把缺失的阅读量/基线/粉丝数当成 0 会把「没数据」误排成「零爆发」；不显式限制粉丝数时，大号日常阅读也会混进低粉榜；新增字段若破坏旧 `.moonpub/trends.jsonl` 解析，老用户样本会直接读不出来；`RadarCommand` derive `Eq` 而新查询结构含 `Option<f64>`，会炸到 `Command` 的等值约束。

**根因：** 低粉爆文的核心是「爆发倍率 = `views / account_read_base`」，分母缺失、为零或没有样本时结果没有定义，必须与真实的 0 阅读区分开；粉丝数只在显式筛选时才是必需条件，否则缺粉丝的样本应当照常参与排名。`TrendSample` 的存取是手写 JSON 字段拼装/提取，新可选字段必须在读侧默认 `None` 才能兼容旧行；CSV 导入则先解析全部行再写入，保持「填错整批不写」的既有契约。

**修复：** ① 新增 `LowfansQuery` 与 `src/radar/lowfans.rs`，把缺 `views`、缺 `account_read_base`、零基线、缺 `followers`（仅在 `--max-followers` 启用时）分别计入 `skipped` 分桶并打印；排序固定为倍率降序 → `views` 降序 → 标题/平台/关键词字典序。② `TrendSample` 增加 `Option<u64>` 的 `followers` / `account_read_base`，`to_json_line` / `from_json_line` 同步，旧行缺键解析为 `None`；`radar add` 与 CSV 导入接受 `--views/--followers/--read-base` 及 `播放量/阅读量/粉丝数/阅读基线` 等别名，非法整数报行号列名原值且整批零写入。③ 去掉 `RadarCommand` 的 `Eq` derive，给 `LowfansQuery` / `RadarCommand` 手写 `Eq`（`--min-ratio` 在 CLI 边界校验有限非负）。④ 命令只读本地去重后的 `trends.jsonl`，不抓取也不搬运外部榜单/正文。

**防复发：** 关键指标缺数据必须显式分桶，不得用 0 参与除法或排序；筛选条件应是显式的，不默认把未知粉丝当低粉。给已有 JSONL/CSV 契约加可选字段时同时补「旧行仍可解析」与「非法值零写入」测试，并同步 help 子命令清单、命令文档与契约测试。带浮点的新查询结构不要硬 derive `Eq`，在边界校验后用受控的手写实现。

**证据：** 单测覆盖倍率排名与 `skipped` 计数、四个过滤器及组合过滤、缺粉丝仅在启用筛选时跳过、同倍率排序与 `--top` 截断、平台/关键词过滤、损坏 JSONL 容错、CSV 别名、空列与非法值零写入；全量 **3635 passed / 2 skipped**，行覆盖 **81.82%**；`check-clean` 4241 函数 / 28 笔历史债，`check-invariants` 90 条。操作记录 `writing/operations/2026-12-27-低粉爆文对标雷达.md`。

**边界：** 纯离线只读本地样本，不抓取外部榜单、不搬运文章正文、不预测平台流量；`followers` / `account_read_base` 仍需用户手工或 CSV 提供；不改 `analyze` / `suggest` 既有排序与发布合规门禁。

### 2026-12-27 选题建议的证据来源与风险提示：只统计本轮实际数据，不预测平台表现

**现象：** 给标题/选题建议补「证据来源 / 风险提示」栏（按 `docs/MEDIA_SKILLS_REFERENCE_ZH.md` §5 候选 ②）有三个坑：固定打印一串来源名会把本轮并没用到的数据说成出处；把「风险提示」写成平台流量建议会滑向猜测；`suggest_titles` 原本就贴近 100 行函数形态上限，直接内联一段会变红。另有既有回归测试 `suggest_titles_reports_unreadable_feedback_without_claiming_no_history` 断言反馈读不出来时输出不含 `无历史依据`，所以哪怕在否定句里写出这几个字也会踩红。

**根因：** 一次建议的证据分散在四类本地输入里——经 `TopicReceipt` 守卫的 `body-*` 钩子、`trends.jsonl` 平台样本、`.moonpub/feedback.jsonl` 反馈、`30-INDEX/reviews/` 复盘；而 `push_history_basis` 只打印文本、不返回统计。风险条件其实是这些计数的确定性事实（样本偏少、缺 `url`/互动字段、无出处钩子被剔除、标题体检提示、历史读取失败），不是对平台的预言。

**修复：** ① `push_hook_block` 改为打印 `证据来源：<source> · 定位：<ref_id>`，不再只给裸 `出处`。② `push_history_basis` 返回 `HistoryBasis { linked, read_failed, feedback_count, review_count }`，`push_feedback_basis` 返回命中条数，不重复读文件。③ `SuggestAudit<'a>` 汇总本轮实际计数，`format_evidence_and_risks` / `format_source_lines` / `format_risk_lines` 输出末段：来源行只对非零计数打印（全为空则明写「本轮没有可核对的本地样本或历史记录」），风险行只报由同一批计数算出的条件，另加固定的「人工核对事实、合规门禁与手机预览」提醒。④ 反馈读不出来时风险文案写「不能据此判断有无历史记录」，既守住不误报的契约又不出现被禁字面串。⑤ 从 `suggest_titles` 抽出 `build_hooks_receipt` / `push_receipt_check`，不新增形态债条目。

**防复发：** 「证据来源」必须从本轮真正消费的数据推导，不能按可能来源的硬编码菜单罗列；「风险提示」只写本地数据的确定性检查与既有人工审查规则，不写平台效果预测。补充否定式解释时也要留意既有负向子串断言。函数贴近形态棘轮时，把审计字段打成结构体并抽走已有块，而不是登记新债。

**证据：** 单测覆盖无样本时的证据/风险段、稀疏样本缺 `url`/互动字段、只列实际观察到的数据来源、反馈读取失败的文案；定向 `radar` 测试 228/228 通过。真实 CLI 在同一篇合成文章上分别以 0 条与 2 条稀疏 `trends.jsonl` 样本烟测，确认钩子 `证据来源` 行、样本来源行与条件风险行均按事实输出。全量数字/覆盖以 `PROGRESS.md` 与 `evidence.json` 为准。操作记录 `writing/operations/2026-12-27-选题建议证据来源与风险提示.md`。

**边界：** 纯离线只读：不调 AI、不联网、不改候选标题或 `TopicReceipt` 置信度、不预测平台表现、不改合规/发布车道；release-please PR #606 与并行会话未触碰。

### 2026-12-26 卡片渐变色系：配色与排版分离、主色只在一处裁决、未知风格名前置报错

**现象：** 给 `moonpub cards` 加 `--style classic|sunset|ocean|midnight`（三套自研小红书卡片渐变色系）有三个坑：渐变风格若仍沿用文章 `theme` 主色会混出不协调配色；任何字号/内边距改动都会动到浏览器实测溢出判据；未知风格名若静默回退成默认值，用户只会以为「它没听见我」。另外 `render_card_pngs` 已在函数形态债务表里记着 7 个参数，直接再加一个 style 参数会抬债。

**根因：** 主色原先只在 `cards.rs` 按文章 `theme` 推导，而浅色网格底色与墨色硬编码在 `card_html::css` 里，风格与主色分属两层、没有单一裁决点。排版几何（字号阶梯、内边距、`.card` 盒子）与浏览器溢出实测共用同一套规则，所以风格功能必须只改颜色。给已有债务函数再加位置参数会静默增加账面债务。

**修复：** ① `card_html.rs` 自研 `CardStyle`（`Classic` / `Sunset` / `Ocean` / `Midnight`）、`STYLE_NAMES`、`CardStyle::parse`（容忍大小写与首尾空白，未知返回 `None`）与私有 `Palette`（底色、墨色、弱化色、代码底色、边框透明度槽位）；`css()` 从调色板取值，`Classic` 输出与引入前逐字节相同（网格底、`.28` 边框、`#475569` 副信息色），单测钉住与旧默认 HTML 完全相等。② `CardPaint { accent, style }` 把主色与风格打包传，`cover_html_with_style` / `inner_html_with_style` / `render_card_pngs` 参数个数不超棘轮；`style_accent()` 给渐变风格返回自带主色、`Classic` 返回 `None`，由 `cards.rs` 一处裁决实际主色并保留 `theme` 映射。③ `generate_cards` 在读取文章之前校验 `--style`，返回 `AppError::UnknownCardStyle`，对外沿用既有 `unknown_option`（43 条错误码注册表不动），下一步 `moonpub help cards`。④ `--style` 走 `path_and_flags_with_values`，路径前后都能写；实际 `style` 与 `accent` 写进 `card-plan.md`、文本摘要、`--json`（`style` / `accent_color`）与 `manifest.json`。

**防复发：** 只改配色的主题不能碰会卡输出的几何；默认风格保持逐字节不变，旧快照与截图才可对照。派生值（主色）只在一处裁决，并分别测「沿用 theme」与「风格覆盖」两条分支。未知枚举值在碰用户文件之前直接拒绝而不是静默回退；flag 取值错误复用既有协议错误码，不扩注册表。函数已贴近形态棘轮时，把相关参数打成结构体而不是再加一个。

**证据：** 单测覆盖风格名往返与拒绝、封面/内页 classic HTML 逐字节一致、三套渐变的底色/主色/墨色输出、未知风格在读取文章前被拒、渐变覆盖 theme 主色并写进计划/摘要、CLI 在路径前后解析 `--style` 与缺值报错。真实 CLI 烟测用本机 Chrome 把 4 张卡片文章分别渲成四种风格并目视截图（暖橙 sunset、冷蓝 ocean、深色 midnight、classic 不变）；`--style neon` 打印合法风格清单并退出 2。全量数字/覆盖以 `PROGRESS.md` 与 `evidence.json` 为准。操作记录 `writing/operations/2026-12-26-卡片渐变色系.md`。

**边界：** 只改颜色——不复制任何外部仓库模板（CSS 独立编写），不改字号、内边距、卡片编号、浏览器溢出实测、合规/发布车道或平台声明；发布前手机预览人工确认与小红书合规优先规则不变。

### 2026-12-26 导出蓝图写作简报：复用校验门禁、不回显 `ref_text`、拒绝 `--declare-ai`

**现象：** 给 `moonpub extract` 加 `--export-brief`（把填好的蓝图槽位导出成给 `draft-from-inbox` / `write` 用的 Markdown 写作简报）有三个坑：可能绕过 `--check-blueprint` 合规门禁；可能把参考 `ref_text` 又带进写作提示里诱导洗稿；`--declare-ai` 看起来能从 `--export-cards` 复用，但简报不是文章，不能写 AI 生成声明。

**根因：** 蓝图输入同时含 `ref_text`（参考原句）与 `new_text`（用户自己填的文案）。简报是写作输入而不是可发布文章；把 `ref_text` 带进简报等于把 `--blueprint` 当初刻意留空的参考原句又送进写作步骤；而把 `ai_generated: true` 写进简报，是对一个「不是 AI 写出来的文章」的文件做虚假声明。

**修复：** ① `export_brief_command` 复用 `check_filled_blueprint`，先落盘 `blueprint-check.json` / `blueprint-check.md`，`report.error_count > 0` 时以 `extract_failed` 拒绝（与 `--export-cards` 同一门禁与错误信封）。② `render_write_brief` 只输出每拍 `new_text`（压成单行列表项）、`suggested_max_chars` 预算与写作提醒，完全不读 `ref_text`，并用「在 `ref_text` 放标记串、断言简报不含它」的单测钉住。③ `--title` 由 `--export-cards` / `--export-brief` 共用；`--declare-ai` 仍只属 `--export-cards`，与 `--export-brief` 同用直接拒绝；`--export-cards` 与 `--export-brief` 互斥；`--contact-sheet` 也拒绝新 flag。④ 导出路径统一走 `resolve_export_paths(command, blueprint, suffix)`（`cards-source.md` / `brief.md`），两种导出的 `--out <目录>` 与 `--out <文件.md>` 行为一致。

**防复发：** 从已校验的中间产物再导出时必须重跑同一校验门禁，并在拒绝前先落盘报告；不要因为输入结构体里带着参考文本就把它回显进写作提示。声明类 flag 必须绑定它真正描述的产物（`--declare-ai` 只给会变成文章的 cards 稿），组合冲突要显式报错而不是静默忽略。

**证据：** 单测覆盖简报渲染（标题覆盖、默认标题、多行压平、预算文案、写作提醒、不含 `ref_text`）、简报导出文本、CLI flag 解析，以及端到端 `export_brief_reuses_check_gate_and_writes_offline_brief` 与拒绝/组合测试（阻断文案、`--declare-ai`、两个导出 flag 同用、`--contact-sheet` 同用）；定向 `extract` 测试 134/134 通过。操作记录 `writing/operations/2026-12-26-蓝图导出写作简报.md`。

**边界：** 简报只是离线文本：不调用 AI、不生成文章、不做事实/语义/版权审核；不负责生成 `write` 文章也不发布任何内容；后续写成的文章仍须走平台 AI 声明、合规/导流门禁与手机预览人工确认。

### 2026-12-26 关键帧拼图：按总时长推 `fps`、缺 `ffmpeg` 只警告，且保持 `extract/v1` 可加字段

**现象：** 给 `moonpub extract` 加 `--contact-sheet`（本地 `ffmpeg` tile 预览图，辅助人工补 `not_recovered` 画面分镜）时有三个边界要定：只知总时长时怎么等间隔抽样、`ffmpeg` 缺失或失败是否该中断整个 extract、以及如何暴露产物而不破坏 `extract/v1` 消费者与 `--blueprint` 输出。

**根因：** `ffmpeg` 的 `fps` 滤镜吃的是帧率而不是目标时间点；`tile` 滤镜要等网格填满或输入 EOF 才吐出一帧。拼图是可选的人工辅助产物，不是 extract 的核心交付，缺工具就让整次拆解失败并不成比例。`extract/v1` 与 `extract-blueprint/v1` 此前已用 `Option` + `skip_serializing_if` 承载 `--blueprint` 可选块，新可选产物必须沿用同一规则。

**修复：** ① 用 `fps = frames / duration`（间隔下限 0.05 秒）与 `tile={cols}x{rows}`（`cols = ceil(sqrt(frames))`），单次 `ffmpeg` 调用写出 `contact-sheet.png`；本机实测 0.5 秒与 1fps 视频在 EOF 时也会 flush 出不满格的拼图，无需逐帧循环。② 抽样从 t=0 起，因此 `contact-sheet.md` 的时间点用 `i * duration / frames`（不是分段中点），如实反映每格画面。③ 非视频输入、孤立 `--sheet-frames`、`--contact-sheet` 与 `--check-blueprint`/`--export-cards` 同用，都在开工前按用法错误拒绝；`ffmpeg` 缺失或读不到时长只追加警告并跳过拼图。④ `Manifest.contact_sheet` 与 `Blueprint.visual_preview` 都是 `Option` + `skip_serializing_if`，未开 flag 时输出结构不变；`--blueprint` 仅在预览存在时追加 `画面抽样预览` 小节。

**防复发：** 可选媒体辅助功能调用外部二进制时，要区分「用法错误」（开工前拒绝）与「工具/环境失败」（警告并继续）；tile/拼图类抽样必须写清网格与近似时间点，并明确它只是人工辅助——不做镜头检测、不去水印、不绕访问控制。

**证据：** 真实 CLI 烟测（10 秒合成视频）：`moonpub extract demo.mp4 --media none --contact-sheet --sheet-frames 9 --blueprint --out /tmp/sheet-test/out` 产出 `contact-sheet.png`（3×3，目视确认 9 格）、`contact-sheet.md`（`| 1 | 00:00 |` … `| 9 | 00:08 |`）、manifest 的 `contact_sheet`（`frames=9, columns=3, rows=3, interval_secs≈1.111`）以及 `blueprint.md` 的 `画面抽样预览` 小节；`--sheet-frames 4` 产出 2×2；`--sheet-frames` 脱离 `--contact-sheet` 按用法错误拒绝。单测覆盖网格布局、抽样时间点、索引渲染、flag 校验、state/manifest/blueprint/README 传递与未知时长警告；定向 130/130 通过。操作记录 `writing/operations/2026-12-26-关键帧抽样拼图.md`。

**边界：** 只做抽样帧，不做镜头/转场/动效识别，不去水印、不绕过访问控制；画面构图、屏幕文字与版权仍须对照原片人工核对；`--sheet-frames` 上限 16（4×4），缺 `ffmpeg` 时拼图缺失并给出警告而不是让 extract 失败。

### 2026-12-26 `taplo-check` 把 `target/` 下参考克隆的 TOML 一起扫：本地门禁 148 条误报全红

**现象：** 本地跑 `just fast` / `just taplo-check`（`taplo fmt --option reorder_keys=true --check`）报 148 条 `the file is not properly formatted`，路径全在 `target/fast-anything-ref`、`target/craft-anything-ref`、`target/ref-sail` 等参考克隆与探针目录里；仓库自身 13 个跟踪 TOML 全部合格。同一命令在 CI 不红（CI 没有 TOML 格式步骤），于是形成「本地红、CI 绿」的假故障。

**根因：** `taplo fmt` 默认 glob `**/*.toml` 不认 `.gitignore`，把 `target/`（273 个 TOML）、被忽略的本地 `moonpub.toml` 与其他缓存目录一并扫描；仓库此前没有任何 taplo 配置。所有 13 个跟踪 TOML 在两处 `taplo --check` 里都能通过，说明不是格式漂移，而是检查范围错了。

**修复：** 新增 `.taplo.toml`，用 `exclude` 排除构建/下载/缓存/生成目录（`target/**`、`**/node_modules/**`、`.moonpub/**`、`.workbuddy/**`、`.workbuddy-ai/**`、`.qoder/**`、`.agents/**`、`.codegraph/**`、`.playwright-cli/**`、`mutants.out*/**`、`dist/**`、`verification/lean/.lake/**`）与被 `.gitignore` 忽略的本地 `moonpub.toml`；保留默认 glob，新增仓库 TOML 仍会被检查。注释写明这份排除表与 `.gitignore` 同批目录，新增缓存目录要同步。

**防复发：** 给工具加「全仓扫描」门禁前先确认它是否尊重 `.gitignore`；不尊重时用该工具自己的配置文件限定范围，并在注释里指明与 `.gitignore` 的对应关系。判断门禁红是「内容不合格」还是「范围错了」时，先看报错路径是否属于仓库跟踪文件——本次 148 条全部落在未跟踪的 `target/` 下，才是关键证据。

**证据：** 修复前 `taplo fmt --option reorder_keys=true --check` rc=1，`found files total=273 excluded=0`、148 条 ERROR 全在 `target/`；新增 `.taplo.toml` 后同一命令 rc=0，日志 `found files total=274 excluded=260`，只检查仓库自身 13 个跟踪 TOML 与 `.taplo.toml` 本身；`just taplo-check` 通过；单独 `taplo fmt ... --check Cargo.toml` 仍 rc=0。

**边界：** 仍是本地与 pre-commit 覆盖；CI test job 暂未安装 taplo，本轮不改变这一点。排除表是显式清单，不替代 `.gitignore` 的单一真源，新增被忽略的缓存目录且含 TOML 时仍需同步这里。

### 2026-12-26 蓝图槽位导出到 `cards` 必须复用校验门禁并中和下游控制符

**现象：** 接通「拆参考 → 填词 → 校验 → 出卡片稿」（`moonpub extract <blueprint.json> --export-cards`）时有两个易漏的坑。一是导出本质是文本转换，可能绕过 `--check-blueprint` 合规门禁，把漏填槽位、广告法高危词或站外导流文案送进 `cards`；二是 `cards` 把 `:::intro` 当封面围栏、把以 `##` 开头的行当内页切分点，而人工或 Agent 回填的 `new_text` 是自由文本，可能恰好含 `:::` 或 `##` 标题行，导致封面围栏提前闭合或一拍被拆成多张卡。

**根因：** 两个文本格式在导出边界相遇：`extract-blueprint/v1` 把 `new_text` 视作不透明拍内容，`cards` 却把特定 Markdown 行视作结构控制符；此前两边都不知道对方的语法约定。

**修复：** ① `export_cards_command` 总是调用 `check_filled_blueprint` 并先落盘 `blueprint-check.json` / `blueprint-check.md`，`report.error_count > 0` 即以 `extract_failed` 拒绝，导出不可能洗白被拦文案，失败时逐拍明细也仍在盘。② 一拍一卡：首拍进 `:::intro` / 封面，其余拍按 `beat_index` 写成 `## 第 N 拍`。③ `escape_card_body` 做最小中和（单拍内独立的 `:::` 改为 `···`、以 `##` 开头的行加前导反斜杠），`escape_yaml_scalar` 负责 frontmatter 标题引用转义。④ `--declare-ai` 只写 `ai_generated: true`（不调用 AI），`--title` 覆盖标题，孤立 `--declare-ai` / `--title` / `--strict` 一律报错；`--json` 输出 `blueprint-cards-export/v1`。

**防复发：** 连接两个基于文本的命令时，先审下游解析器的控制 token，在边界处转义或拒绝，绝不能把用户自由文本当成结构语法；由已校验中间产物派生的导出命令必须重新跑同一道门禁（不能假定之前已校验过），且拒绝前先落盘报告。

**证据：** 真实 CLI 烟测（`/tmp/bp2cards`）：`extract ref.srt --blueprint` → 填 3 拍 `new_text` → `extract blueprint.json --export-cards --declare-ai --title "我的做同款卡片"` → `moonpub cards blueprint.cards-source.md` 产出 `cards: 3 (cover + 2 sections)`，`card-plan.md` 为 `## 01 · 封面`、`**02 · 第 2 拍**`、`**03 · 第 3 拍**`；导出回报 `beats: 3 -> cards: 3 (cover 01 + inner 02..)`、`declare_ai: true`、`warnings: 0`。单测覆盖首拍/内页映射与控制符中和；定向 174/174 通过。操作记录 `writing/operations/2026-12-26-蓝图导出cards稿.md`。

**边界：** 纯离线、一拍一卡，不按字数自动合卡/拆卡，不生成 `write` brief，也不判断手机端排版是否溢出（`cards --png` 仍对溢出硬失败）；`not_recovered` 里的画面分镜仍由人工核对，平台手机预览、用户确认与发布门禁不变。

### 2026-12-26 回填校验门禁复用 `ExtractFailed` 而非 `PreflightGateFailed`：避免错挂 preflight 课例，且严格失败前先落盘完整报告

**现象：** 给 `moonpub extract --blueprint` 补下半环 `--check-blueprint [--strict]`（校验填好的 `new_text` 是否有漏填、超字数、照抄参考句、广告法高危词或站外导流）时，需要选一个「严格模式失败」的错误码。表面看 `AppError::PreflightGateFailed` 与 `preflight --strict` / `health --strict` 语义最像；但查 `src/protocol/error.rs` 发现它把 `summary` 写死为 `"preflight --strict found failing checks."`、课例写死为「微信摘要 120 字上限被当成 120 字节」，若复用会让蓝图校验的 `error/v1` 带上完全无关的微信课例——与 2026-12-25 #665 刚修过的「无视频链接误报 internal_error 附 CI 编译课例」是同一类错误。

**根因：** `PreflightGateFailed` 的 `next_command` 虽由运行时提供，但摘要与课例是按 preflight 历史问题静态绑定的，不能脱离原命令复用；而 `PreflightGateFailed` 返回 `Err` 时，`main.rs` 在 `--json` 下直接打印 `error/v1`，会吞掉细粒度的检查报告。另有一个易踩的细节：`Path::parent()` 对裸文件名（如 `blueprint.json`）返回 `Some("")`，直接 `create_dir_all("")` 会 ENOENT。

**修复：** ① 复用 #665 已有的 `AppError::ExtractFailed { message, hint }`（`code=extract_failed`，不新增错误码，43 条错误码注册表契约不动），`message` 自报 `--check-blueprint --strict 发现 N 项阻断问题` 与逐条原因，`hint` 指向落盘的 `blueprint-check.md` / `.json`；静态 `first_check` 里残留 yt-dlp 字样但运行时的 `message`/`hint` 与 `next_step=moonpub help extract` 均指向正确方向。② 在 `--strict` 判定之前**总是**把 `blueprint-check.json` 与 `blueprint-check.md`（`blueprint-check/v1`）写到蓝图同目录或 `--out`，这样即使严格模式失败、stdout 被 `error/v1` 占用，逐拍明细仍可查。③ 输出目录对 `path.parent()` 过滤空路径再用 `"."` 兜底。④ 错误分级对齐 MoonPub 既有发布门禁：`unfilled` / `copy_risk` high-risk / `diversion` 为 error，`over_budget` / `copy_risk` notice / 与 `ref_text` 最长连续重合 ≥12 字为 warning，只有 error 让 `--strict` 变红。

**防复发：** 新增命令挑错误码时，不能只看 `code` 名是否相近，必须同时检查 `protocol/error.rs` 的 `summary()` / `lesson()` / `example_next_step()` 是否绑定了别的命令语境；宁可复用带自定义 `message`/`hint` 的本域错误码，也不要让 `error/v1` 输出无关课例。凡是「严格模式可能失败」的检查命令，详细报告应在返回 `Err` 前先落盘，别只放在被 `error/v1` 替换掉的 `Ok` 返回里。

**证据：** 真实 CLI 烟测：填好两拍（第 2 拍含 `全网第一`、`最好`、`加微信` 并照抄 17 字参考句）后 `moonpub extract <blueprint.json> --check-blueprint --json` 退出 0 并返回 `blueprint-check/v1`（`status=fail`、`error_count=2`、`warning_count=3`）；加 `--strict` 退出 1、`error/v1` 的 `code=extract_failed` 且 `message` 精确列出 `copy_risk_high` 与 `diversion`、提示指向 `blueprint-check.md`，磁盘报告仍在；改干净后 `--strict` 返回 `status=pass` 退出 0。开发期三条测试先红（`你好世界` 4 字误写 5 字、11 字参考句低于 12 字阈值、夹具未清空 `out` 指向 `--out` 目录），修正夹具与预期后定向 170/170 通过。操作记录 `writing/operations/2026-12-26-蓝图回填校验门禁.md`。

**边界：** 纯文本规则，不做语义/事实/画面版权审查；重合检测只比本拍 `new_text` 与本拍 `ref_text` 的最长连续公共子串（各截断 400 Unicode 字符），不是全网查重；字数预算是 5 字/秒启发式，落成前仍须手机预览与人工朗读。

### 2026-12-26 字幕只存起始秒丢掉 `-->` 结束标签 + `is_some_and` 漏判 `None`：末拍时长与「未恢复」提示双错

**现象：** 在 `moonpub extract` 上加 `--blueprint`（把参考文稿切成「做同款」节拍槽位）时，首轮 `.srt` 集成测试预期末拍 `end_secs == 10.0`（取自 `00:00:06,000 --> 00:00:10,000`），实际为 `None` 且 `not_recovered` 多报了一条「末拍结束时间未知」；随后补写的单测 `non_monotonic_or_partial_timestamps_never_yield_zero_or_negative_budget` 又发现：当**末拍 cue 本身没有时间戳（`secs=None`）**时，`not_recovered` 里反而不出现「末拍结束时间未恢复」。

**根因：** 两层叠加：① `src/extract/transcript.rs` 的 `Cue` 只有 `secs: Option<f64>`，`parse_cues` 用 `parse_timing_start` 只切 `-->` 前半段，`parse_whisper_json` 也只取 `from`/`start`，把字幕结束标签与 whisper `to`/`end` 全部丢掉；本地 `.srt` 没有视频容器（`metadata.duration_secs=None`）时，末拍只能用「无结束标签」兜底成未知。② 写 `last_end_unknown` 时用了 `cues.last().and_then(|c| c.secs).is_some_and(...)`——`Option::is_some_and` 在 `None` 分支恒返回 `false`，把「末拍根本没起始秒、结束时间必然未知」误判成「末拍结束时间已知」。

**修复：** ① `Cue` 增加可选字段 `end_secs`：`parse_cues` 解析 `-->` 后半段并过滤 `end > start`（防脏标签），渐进式字幕延长与同秒合并同步刷新 `end_secs`；`parse_whisper_json` 同时读取 `offsets.to` 与 `end`；纯文本 `[mm:ss]` 文稿保持 `end_secs=None`。`build_beats` 结束时间优先级改为「字幕/whisper 自带 `end_secs` → 下一拍起点 → 末拍参考总时长」，`not_recovered` 只在真的发生估算或缺失时提示（「无字幕结束标签按下一拍估算」与「末拍结束未恢复」分开写）。② `last_end_unknown` 改为对计算后的 `beats.last()` 判 `end_secs.is_none()`（显式 `match` / `is_none_or` 覆盖 None），不再用 `is_some_and` 掩盖空值。原有 `timestamped_markdown()` 与 AI 提示词格式完全不变。

**防复发：** ① 解析字幕/时间轴数据结构时，只要源格式有结束时间，模型里就应保留（哪怕消费方暂时只用起始秒），下游估算「时长」才不会被迫用猜测替代已知事实。② 表达「最后一项状态未知」时，优先对**计算结果**（`beats.last().end_secs.is_none()`）判空，慎用 `Option::is_some_and` 去判定一个「本身为 `None` 就是未知」的输入——`is_some_and` 的 None=false 语义在这里正好反向。③ 关键边界组合（`secs=None` 的末拍、`end <= start` 的脏结束标签、同秒/乱序起点）必须写进单测夹具，不能只测规整 SRT。

**证据：** 测试修复前实跑失败：`non_monotonic_or_partial_timestamps_never_yield_zero_or_negative_budget` 在 `blueprint.rs` 断言 `末拍结束时间未知` 失败（`is_some_and` 对 None 返回 false）；`blueprint_flag_writes_slot_files_offline_without_ai_and_is_additive_in_manifest` 在末拍 `end_secs` 断言失败（`Cue` 丢了 `10.0` 结束标签）。补 `end_secs` 与修正判空后，定向 165 条（extract / help / readme_commands / doc_version_contract / module_boundaries）全过；实跑 `moonpub extract <3行srt> --media none --blueprint --json`（无 AI key）输出 `blueprint.beats=3`、`not_recovered_count=1`（仅剩画面分镜未做视觉分析），末拍时间槽 `[00:07 → 00:12]`、建议上限 25 字、`new_text` 为空，且未传 `--blueprint` 的对照组 manifest 无 `blueprint` 键。参考核对文档 `docs/POPOST_REFERENCE_ZH.md`。

**边界：** `--blueprint` 是离线规则切分，一拍一条 cue、不做逐帧镜头/转场/动效识别；5 字/秒口播语速与 `opening/body/closing` 位置角色都是启发式估计，必须人工朗读与观看原片核对；Popost 为 `LicenseRef-Popost`（修改版 Apache 带商用/衍生分发限制），本实现未复制其任何代码、模板或提示词。

### 2026-12-25 包发布侧只重扫广告法词不重扫硬禁词：打包后往 `note.md`/`caption.txt` 加「加微信/外链」可绕过快照 `passed=true`

**现象：** 小红书、视频号、抖音、快手四条「离线包 → 浏览器发布」车道在加载合规包时，只检查打包写入的 `checks.json.passed` / `compliance.json.overall_passed`（或再查 `forbidden_is_hard_gate=true`），随后对当前磁盘文案**只重扫 `copy_risk` 的 `high-risk`**，从不重新调用各包的 `forbidden_hits`。实测（单测复现）：先用干净文案打出 `passed=true` 的包，再直接往包内 `caption.txt` / `note.md` 写入「加微信」「https://…」「github.com」「收款码」，计划照样通过，可进入 `--execute` 填表链。

**根因：** 把「打包时刻的硬禁词快照」误当成了「发布时刻的硬禁词门禁」。`checks.json` 的 `passed` 只对打包那次扫描成立，而 `plan_from_package` / `plan_package` 随后又是从磁盘实时读 `caption.txt` / `copy.txt` / `note.md` 去填表单——重扫了 `copy_risk` 却漏了同为硬门禁的 `forbidden_hits`，两套扫描范围不一致。此外 `allowed_terms`（`--allow-terms` 豁免词）只存在包内 JSON 里，若重扫直接采信 JSON 而不复核 `NOT_WAIVABLE`（原本只在 CLI 入口 `parse_allow_terms` 校验），手工篡改 `allowed_terms` 还能豁免「扫码」这类不可豁免词。

**修复：** ① `xhs.rs`（`load_selected_note_plan` 重扫 `note.md`，命中则把该篇 `passed` 判为 false 并写警告，复用原有 `!report.passed` 拒绝逻辑）、`channels_publish.rs`（重扫 `copy.txt`/`title.txt`）、`douyin_publish.rs`（重扫 `caption.txt`/标题）、`kuaishou_publish.rs`（重扫最终 `description`）统一在生成计划前重扫各包同一个 `forbidden_hits`；② 小红书/视频号重扫的 `allowed_terms` 只取包内记录，并经新加的 `filter_waivable_terms` 过滤掉 `NOT_WAIVABLE`（不改动打包端 `forbidden_hits` 原有函数契约与单测）；③ `copy_risk` 新增 `induced-share-unlock` `high-risk` 规则（交换条件词与「转发 N 个群」数字规则，原 `induced-sharing` 6 词保持 `notice` 不误伤科普文），抖音/快手/视频号包 `FORBIDDEN` 补「收款码」。

**防复发：** 凡「打包端写 passed 快照、发布端按当前文件填表」的架构，发布端必须把**所有**硬门禁函数（不只是 `copy_risk`）按同一口径对实际填表文本重跑一遍；新增一条打包硬门禁时同步检查它的发布侧重扫点。把 `NOT_WAIVABLE` 这类只写在 CLI 解析层的约束，下沉成发布侧读 JSON 时的过滤函数并配「篡改 JSON 也不能豁免」的负向测试。

**证据：** 4 条发布侧回归测试（`plan_rescans_live_caption_for_forbidden_words_after_packaging`、`plan_rescans_live_copy_for_forbidden_and_respects_waivers`、`plan_rescans_live_description_for_forbidden_words_after_packaging`、`plan_package_rescans_note_md_and_ignores_tampered_not_waivable_terms`）覆盖干净包放行、改字后拦截、改回干净后恢复、`allowed_terms` 篡改仍拦 `NOT_WAIVABLE`；另有 `filter_waivable_terms` 单测与 `copy_risk` 2 条分层测试。rebase 到最新 main 后全量 3511 passed / 2 skipped。操作记录 `writing/operations/2026-12-25-抖音小站参考与包发布硬禁词重扫.md`。

### 2026-12-25 移植公开视频拆解能力为 `moonpub extract`：文稿 H1 重复入正文、小时时间戳与 `bili` 口径不一致、无视频链接误报 `internal_error`

**现象：** 按 DouSnap 类公开内容拆解工作流新增 `moonpub extract <url|file|dir>` 时，本地 Markdown 文稿把首行 H1 也当口播正文，导致 `transcript.md` 与 `metadata.title` 重复、行数偏大；超过一小时的 VTT 时间戳测试按 `[01:02:03]` 断言，但实际沿用 `bili subtitle` 口径输出 `[1:02:03]`；补完四份命令文档与帮助说明后，`help::tests::overview_fits_on_one_screen` 因总览涨到 110 行变红，README 新增的示例命令又必须能被 `Options::parse` 真实解析；拿用户分享的公开推文实跑时，`yt-dlp` 明确返回 `No video could be found in this tweet`，却被归成 `internal_error` 并附上无关的 CI 编译课例，提示还叫用户去安装/升级 `yt-dlp`。

**根因：** 新链路直接复用纯文本解析器，却没把「文章标题已进入 metadata」作为约束写进 `parse_plain_transcript`；VTT 格式化复用了既有 `format_stamp`，测试却按另一个约定期待补零；MoonPub 的命令合同把帮助总览行数与 README 行首 `moonpub ...` 示例都锁成了测试，新命令必须同时满足注册表、文档与可解析性。

**修复：** ① `src/extract/transcript.rs` 在 `cues` 为空时跳过正文首行 H1，并更新对应单测；保留 `[h:mm:ss]` 与 `bili` 一致，修正测试期望；② 新增 `src/extract/{mod,cli,media,tools,ai,pack,transcript}.rs`，链接走本机 `yt-dlp`、可选 `whisper-cli`（须显式模型）、本地图片 OCR（仅 OpenAI 视觉）、AI 默认关闭，产物统一写 `metadata.json` / `manifest.json`（`extract/v1`）/`transcript.md` / `README.md`，AI 文案用 `copy_risk` 提示；③ `src/help.rs`、`src/cli.rs`、`src/app.rs`、`src/error.rs` 与 `README*.md` / `docs/COMMANDS*.md` 同步接入，帮助总览上限随新命令从 109 调到 110 并注明日期；④ 边界写进帮助与文档：只处理公开或有权内容、不去水印、不绕过访问控制，拿不到文稿只警告不编造；⑤ 新增 `ErrorCode::ExtractFailed`（`extract_failed`，错误码 42→43）与 `metadata_failure_hint`：`yt-dlp` 报 no-video / unsupported URL / 缺工具 / 超时分别给出对应提示，不再借 `internal_error` 的无关课例。

**防复发：** ① 从字幕/文稿转写正文时，标题与正文归属只能有一个来源，纯文本解析器要显式跳过已成为 metadata 的 H1；② 时间格式一旦复用已有模块就以既有模块口径为准，测试不能另造约定；③ 新增 CLI 命令必须同步四份面向用户的命令清单并运行 `help`、`readme_commands`、`doc_version_contract` 契约测试，README 示例必须能过 `Options::parse`，帮助总览行数变化要在测试里写明日期与原因。

**证据：** `moonpub extract /tmp/moonpub-extract-smoke/note.txt --media none --out /tmp/moonpub-extract-smoke/out --json` 实跑输出 `extract/v1` 紧凑 JSON（`kind: local-transcript`、`lines: 2`、`chars: 20`、`timestamped: true`），落盘 `README.md` / `manifest.json` / `metadata.json` / `transcript.md`；未配置 AI 时 `--summary` 如实报 `missing env var: DEEPSEEK_API_KEY`；对用户分享的公开推文实跑 `extract ... --media none --json` 得到 `yt-dlp` 的 `No video could be found in this tweet`，修复后 `error/v1` 返回 `code: extract_failed`、说明纯文字/图片推文不在视频提取范围且不再携带无关 lesson；`extract` 模块 43 条测试、全量 3499 passed / 2 skipped；`cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features --tests --benches -- -D warnings`、`./scripts/check-clean.sh --selftest` 与当前树 `./scripts/check-clean.sh`（3909 个生产函数、28 笔历史债，预算内）、`./scripts/lint-docs.sh --changed`、`./scripts/check-invariants.sh`、`./scripts/check-gates.sh` 均通过。

**边界：** 本轮实跑本地文稿的无 AI 路径与一条公开无视频推文的失败路径；真实视频链接抓取、字幕可用性与 `whisper-cli` 转写质量未在离线环境实测，以本机 `yt-dlp` / 平台实际提供为准；不做去水印与访问控制绕过，OCR 仅 OpenAI 且受 5 张 / 8 MiB / 20 MiB 限制。

---

### 2026-12-25 `humanize` 去 AI 味留下「总的来说，！」：只删词不收句末标点、套话换皮、最终缺一道全局清理

**现象：** 拿典型 AI 套话样文（`在这个时代，我们不难发现，……赋能创作者。总而言之，未来可期！`）实跑 `moonpub humanize <file>`，输出末尾变成 `总的来说，！`——`未来可期` 被删了，感叹号 `！` 却悬空粘在逗号后；`总而言之` 只是被换成 `总的来说`，另一个套话还在。

**根因：** ① 阶段 2 `replace_ai_words` 把 `总而言之→总的来说`、`综上所述→总结一下` 做同义替换，属于套话换皮；② 阶段 5 `replace_bland_conclusions` 直接 `out.replace(p, "")` 只删词组本身，不管它后面的 `！/。/？` 与前面的 `，`；③ `collapse_punctuation` 只在阶段 1、5 内部调用，阶段 6 `reduce_em_dashes`（超量破折号换成 `，`）之后没有收尾清理，且旧实现只检查整个字符串的 `starts_with('，')`，多行文章非首行的句首逗号与孤标点行都不会处理；④ 清理空格用全局 `replace("  ", " ")` 会把列表/代码的行首缩进也吃掉。

**修复：** `src/humanize.rs` 中 `总而言之` / `综上所述`（连同紧随逗号）改为直接删除并补 `在这个时代，` / `我们不难发现，` 填充词；通用结论先替换 `，{p}！/。/？` 为句末标点、再删 `{p}！/。/？` 与裸 `{p}`；`humanize` 末尾新增阶段 7 统一跑逐行 `clean_line_punctuation`（合并 `，，`/`。。`、修 `，！`/`，？`/`。，`、去行首/行尾悬空逗号并保留 `indent` 缩进，整行只剩残留中文标点时清空该行，保留换行与 `---` 分隔线）。

**防复发：** 字符串替换管线的每个删词规则都要考虑「相邻标点归属」，且最终必须有一道在所有改写阶段之后运行的收尾清理；清理缩进敏感文本时空格折叠只能作用于去掉行首缩进后的正文；新增删词规则必须配「输入整句、断言整句精确输出」的测试，不能只断言 `!output.contains(词)`（那样 `总的来说，！` 也能通过）。

**证据：** 修复前后对同一 `/tmp` 样文的实跑输出（前：`…总的来说，！`；后：`AI 工具无疑是一把双刃剑。它不仅能够提升效率，更重要的是帮助创作者。`）；`src/humanize.rs` 新增 4 条精确输出回归测试（含缩进与 `---` 保留、孤标点行清空、破折号收尾），`humanize` 定向 13 条测试全绿。操作记录 `writing/operations/2026-12-25-自媒体Skill参考与humanize标点修复.md`。

---

### 2026-12-25 覆盖率阶段偶发失败：`temp_dir` 用 `pid + seq` 却不先清理目录，pid 复用时吃到旧测试残留的封面文件

**现象：** `./scripts/evidence.sh record` 在 llvm-cov 插桩阶段红了一条 `douyin_article::tests::build_plan_uses_frontmatter_and_warns_when_cover_missing`（`prepared.plan.cover.is_none()` 断言失败），而同一份代码普通 `cargo nextest run` 全绿；失败依赖进程号是否恰好复用了历史测试留下的 `/tmp` 目录。

**根因：** `douyin_article.rs` 测试模块的 `temp_dir(tag)` 用 `std::process::id()` + 进程内原子 `TEMP_SEQ` 拼目录名并只做 `create_dir_all`。不少旧测试结束时没有 `remove_dir_all`，一旦操作系统复用 pid，上一次运行同 tag 同 seq 写下的 `demo.cover.png` 会原样留在目录里，后续 `build_plan` 自动找到默认封面 `<stem>.cover.png`。

**修复：** `temp_dir` 改调新辅助函数 `fresh_temp_dir`：先 `remove_dir_all`（忽略不存在错误）再 `create_dir_all`，保证每次拿到的都是干净空目录；补回归测试 `temp_dir_removes_stale_files_from_reused_pid_and_seq`，直接向预填了残留封面的目录调用 `fresh_temp_dir` 并断言残留已消失。

**防复发：** 临时目录名只要含 pid（无随机熵），创建前就必须先清空同名目录或改用 `tempfile::TempDir` 自动唯一命名与 Drop 清理；测试断言「文件不存在」前必须确认目录本身不是继承来的旧目录。

**证据：** 本轮 `evidence.sh record` 覆盖率阶段的真实失败栈（`prepared.plan.cover.is_none()` at `src/douyin_article.rs:3016`）；修复后重跑 `./scripts/evidence.sh record` 与新增回归测试。

**边界：** 本仓其它测试模块若仍用 `pid + 固定 tag` + `create_dir_all` 且不清理，理论上有同类隐患，本轮只修实际踩到的 `douyin_article` 一处，不全局扫描改写。

### 2026-12-25 抖音文章直发与 B 站专栏只拦广告法高危词、不拦站外导流：`--execute` 照样开浏览器填表 / 存草稿

**现象：** 共享导流词表抽出来后只接了 `xhs-longform` 与 `xhs-skill-upload`；`douyin-article`（含 `publish-all --douyin-article`）和 `bili article --execute`（含 `--draft-only`）仍只扫 `copy_risk` 与 `ai_generated`，正文里写「加微信 / 私聊 / github.com」时预演无提示、执行照常开浏览器填表或存草稿提交审核。

**根因：** 两条车道的 `prepare` / `build_plan` 从未调用导流扫描；`DouyinArticlePlan` 与 `ArticleBody` 没有 `diversion_hits` 字段，`src/diversion.rs` 的警告/拒绝文案又写死了小红书判例措辞，其它平台不能直接套用。

**修复：** ① `src/diversion.rs` 的 `warning` / `refusal` 增加 `platform_reason` 参数，导出 `XHS_PLATFORM_REASON`（沿用原措辞）与 `DIRECT_LANE_PLATFORM_REASON`（「站外导流与联系方式属平台违规风险」，不臆造判例）；② `douyin_article.rs` 新增 `diversion_hits` 字段、`collect_diversion_hits` 与 `execute_diversion_gate`，文案扫描与警告合并进新辅助函数 `scan_text_compliance`（避免 `build_plan` 超 100 行触发形态棘轮），`run_douyin_article` 按「AI → 文案高危词 → 站外导流 → 浏览器」硬拒；③ `bili/article.rs` 新增 `diversion_hits` 与 `execute_diversion_gate` 并接入 `prepare`、`render_plan`、`run`，`bili/cli.rs::run_article` 在文案高危词闸之后、读凭据前调同一道闸。同步 `src/help.rs`、文档与平台规则索引。

**防复发：** ① 每个读 Markdown 正文、会写平台状态的直发车道都要在预演 `prepare` 阶段消费 `src/diversion.rs`，执行闸固定顺序「AI 声明 → 文案高危词 → 站外导流 → 凭据 / 网络」；② 用一条同时含两类命中与一条只含导流的测试分别锁住「优先级」和「入口不旁路」（`bili/cli.rs` 单独测 `run_bili`）；③ 不臆造未核实的平台判例措辞，跨平台共用保守风控理由。

**证据：** 本门禁新增 5 条测试（`douyin_article` 2 条、`bili::article` 2 条、`bili::cli` 1 条），另加 `temp_dir` 残留清理回归测试 1 条；定向相关车道 333 passed；全量 3452 passed / 2 skipped（基线 3446，+6）；`check-clean` 3783 生产函数 / 28 笔在册债。

**边界：** 词表是行为启发式、不是平台判据；未真机复测拒绝路径（纯本地判定，拒在浏览器 / 凭据之前）；无 `--allow-terms` 豁免；`bili submit` / `bili images` 等非文章直发仍只有 `copy_risk` 门禁；未改 `src/copy_risk.rs`，未跑变异测试。

### 2026-12-25 公众号贴图车道没有 AI 声明参数：`wechat-image --publish` 与 `publish-tupian` 仍会直接群发 / 点发表

**现象：** 公众号文章车道（`push` / `publish --target wechat-draft` / `ship`）、小红书、抖音、快手、B 站、视频号、X、YouTube 都已消费 AI 声明门禁，但贴图车道是最后一个缺口：`wechat-image` 没有 `--ai` 参数，`publish-tupian` 也不消费贴图留档里的 AI 声明，AI 生成的贴图仍能 `--publish` 直接群发或在后台自动点「发表」（草稿 API 写不进平台「AI 生成」内容声明，只能人工在后台勾选）。

**根因：** `wechat_image::ImagePostRequest` 没有 AI 声明字段；`.moonpub/wechat-image/<stem>.draft.json` 是 `draft/add` API 请求体，不能塞自定义字段；`publish-tupian` 只有文案 `copy_risk` 闸，不读贴图留档的声明。

**修复：** ① `src/wechat_image.rs`：`ImagePostRequest` 新增 `ai_generated`，`ImagePostOutcome` 新增 `ai_declaration_required`；`run_image_post` / `run_image_post_with` 最前调 `image_post_ai_declaration_gate`（`--ai` + `--publish` 在换 token 之前返回 `AppError::BuildFailed { step: "wechat-image" }`，排在文案 `copy_risk` 之前）；草稿路径建完草稿后写 `.moonpub/wechat-image/<stem>.draft.meta.json` 侧车（`write_ai_declaration_meta`），文本报告追加 AI 声明警告，`--json` 加 `ai_declaration_required`；`local_draft_ai_declaration(dir, title)` 扫描 `*.draft.meta.json` 精确匹配标题与 `ai_declaration_required: true`。② `src/publish.rs`：新增 `publish_tupian_ai_declaration_gate_in` 与合成闸 `publish_tupian_compliance_gate_in`（AI → copy_risk），`publish_tupian` / `run_publish_tupian_command` 改调合成闸，且在 `--force` 分支之前调用（`--force` 不豁免）。③ `src/cli.rs` / `src/app.rs` 接线 `--ai`；`src/help.rs` 加 notes；`src/whitelist_runtime.rs` 测试构造补字段。

**防复发：** ① 拒绝顺序固定「AI 声明 → 文案高危词 → 换 token / 开浏览器」，`wechat-image` 与 `publish-tupian` 各用一条同时命中两类问题的测试锁住优先级；② 不改 `draft/add` API 请求体，声明走独立 `.draft.meta.json` 侧车，既有 `local_draft_copy_risk` 会跳过无 `articles` 的侧车 JSON；③ 侧车匹配必须同时看标题与 `ai_declaration_required`，避免别的贴图被误拦；④ 草稿路径只警告，真群发与自动点发表都硬拒。

**证据：** 新增 5 条测试（`wechat_image::tests` 4 条、`publish::tests` 1 条）并更新 whitelist contract 的 JSON keys 断言；定向 34 passed，全量计数见 `evidence.json`。

**边界：** 只认显式 `--ai`，不猜图片是否 AI 生成；侧车只按标题匹配（同名草稿本就靠标题区分）；未真机复测拒绝路径（纯本地判定，拒在换 token / 开浏览器之前）；未跑变异测试；不改 `src/copy_risk.rs`。

### 2026-12-25 小红书 Skill 上传只拦广告法高危词、不拦站外导流：名称 / 简介 / 介绍可带微信与裸域名直接上传

**现象：** `xhs-longform` 已在预演与 `--execute` 重扫站外导流与联系方式（二维码 / 微信 / 私聊 / 私信 / 外链 / 裸域名 / 电话），但同一平台另一条直发车道 `xhs-skill-upload` 只重扫 `copy_risk` 的 `high-risk`；Skill 名称、简介、详细介绍里写「加微信 / 私聊 / github.com」仍能一路 `--execute` 打开浏览器并点「发布Skill」，与用户「小红书账号已违规、合规优先」的要求相左。

**根因：** 导流词表与 `word@origin` 命中格式只写在 `src/xhs_longform.rs` 的私有常量与辅助函数里，`xhs_skill.rs` 没有可复用的入口；`SkillUploadReport` 也没有 `diversion_hits` 字段。

**修复：** ① 新增 `src/diversion.rs`（`DIVERSION_TERMS`、`DiversionFinding`、`scan_field`、`list_findings`、`warning`、`refusal`），把 `xhs_longform` 的私有实现迁到共享模块并保留 `XhsLongformDiversionFinding` 类型别名，保留原有措辞与测试；② `src/xhs_skill.rs` 新增 `SkillDiversionFinding` 别名、`diversion_hits` 报告字段与 `scan_skill_diversion(name, intro, details, tags)`，预演警告并写进 `--json`，`--execute` 在文案高危词闸之后、打开浏览器之前硬拒；③ 同步 `src/help.rs`、`docs/COMMANDS*.md`、`README*.md`、`docs/PLATFORM_RULES_ZH.md`。

**防复发：** ① 同一平台的直发车道共享同一份导流词表与警告/拒绝措辞，新增车道直接调 `src/diversion.rs`，不再复制词表；② 拒绝顺序固定「文案高危词 → 站外导流 → 浏览器」，并用一条同时命中两类的测试锁住优先级；③ 导流词表刻意不含「公众号」等主题词与地域隐私词，与 `xhs_package::FORBIDDEN` 分开维护，避免整篇文章或 Skill 介绍误伤。

**证据：** 新增 5 条测试（`diversion::tests` 2 条、`xhs_skill::tests` 3 条）；定向 `xhs_skill` 35 passed、`xhs_longform` 29 passed；全量计数见 `evidence.json`。

**边界：** 词表是行为启发式、不是平台判据；未真机复测 `--execute` 拒绝路径（纯本地判定，拒在打开浏览器之前）；无 `--allow-terms` 豁免；不改 `src/copy_risk.rs`，未跑变异测试。

### 2026-12-25 B 站专栏长文不读 frontmatter `ai_generated`：`bili article --execute`（含 `--draft-only`）仍会存草稿 / 提交审核

**现象：** AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）落盘时强制写 frontmatter `ai_generated: true`；公众号、小红书、长文、抖音、快手、B 站离线包、视频号、X、YouTube 都已消费，但 B 站专栏直发 `bili article --title ... --file <md> [--draft-only] [--execute]` 只读 `copy_risk`：预演无 AI 警告、报告无声明字段，`--execute` 照常读 `BILI_COOKIE` 并 POST `/x/article/creative/draft/addupdate`（非 `--draft-only` 还会 POST `/x/article/creative/article/submit`）。这是 AI 声明门禁在文章车道里的最后一个缺口。

**根因：** `ArticleBody` 没有 `ai_generated` 字段；`prepare` 把 frontmatter 直接 `strip_frontmatter` 丢掉、只读正文可见字数与广告法高危词；`run_article` 与 `article::run` 都只有 `execute_copy_risk_gate` 一道闸。

**修复：** ① `src/bili/article.rs`：`ArticleBody` 新增 `ai_generated: bool`；`prepare` 用 `crate::article::parse_frontmatter(&raw).ai_generated` 或 `plan.article` 指向的原文章 frontmatter（任一为真即生效）；新增 `ai_declaration_warning(bool)` 与 `execute_ai_declaration_gate(&ArticleBody)`；`render_plan` 在 AI 声明时追加 `warning:` 行；`run` 入口在 `execute_copy_risk_gate` 之前调 AI 闸。② `src/bili/cli.rs::run_article`：预演早退之后、`execute_copy_risk_gate` 与读凭据之前调 `article::execute_ai_declaration_gate`。③ `tests/module_boundaries.rs`：`bili->article` 依赖边加入扫描器自检已知清单并更新 `bili` 规则说明（只读 frontmatter 声明，不引入发布链）。④ `src/help.rs`、`docs/COMMANDS*.md`、`README*.md`、`docs/PLATFORM_RULES_ZH.md` 同步。

**防复发：** ① 每条读 Markdown 文章、会写平台状态的车道都要在 `prepare` 阶段消费 `ai_generated`，拒绝顺序固定「AI 声明 → 文案高危词 → 凭据 / 网络」；② `--draft-only` 也是写平台，不能因「只存草稿」放行；③ 新增跨模块只读依赖时同步 `tests/module_boundaries.rs` 的已知依赖边，锁住扫描器还能看见它；④ 投稿正文与台账文章分离时，任一声明即生效，避免把干净正文副本当绕过口。

**证据：** 新增 3 条测试：`bili::article::tests::frontmatter_ai_declaration_warns_on_preview_and_refuses_execute_before_copy_risk`、`bili::article::tests::linked_article_frontmatter_also_triggers_ai_declaration`、`bili::cli::tests::article_execute_refuses_ai_declaration_before_copy_risk_and_credentials`；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** 只认 frontmatter `ai_generated: true`（`bili article` 没有 `--ai` 参数），`false` 不误判；未真机复测拒绝路径（门禁在存草稿 / 读凭据之前，纯本地判定）；`bili submit` / `bili images` 的视频 / 动态车道没有文章正文输入，仍只有 `copy_risk` 门禁；不改 `src/copy_risk.rs`，未跑变异测试。

### 2026-12-25 X（推特）与 YouTube 车道不读 frontmatter `ai_generated`：`--execute` 照样过台账 / 读凭据 / 开浏览器

**现象：** AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）落盘时强制写 frontmatter `ai_generated: true`；公众号、小红书、抖音、快手、B 站、视频号的文章车道都已消费，但 `twitter-publish --article <md>` 与 `youtube upload --article <md>`（含 `publish-all --twitter-text / --twitter-text-file` 与 `publish-all --youtube-video`）只读 `copy_risk`：预演无 AI 警告、报告无 `ai_generated`，`--execute` 照常过台账 / 读 OAuth 凭据 / 打开浏览器填表提交。更隐蔽的是 `publish-all` 的 YouTube 车道此前根本没把 `<article.md>` 透传给 `youtube upload`，所以即便 YouTube 车道以后加了 frontmatter 判定，总控仍会漏掉。

**根因：** `twitter_publish.rs` 的 `TwitterPublishOptions` / `TwitterReport` 没有 `ai_generated` 字段；`youtube/plan.rs` 的 `CheckedPlan` 没有 AI 声明字段、`VideoPlan::check()` 只读 `article` 路径却从未读取文件内容；`app_syndicate.rs` 的 `twitter_ai_declaration_gate` 与 `youtube_argv` 的 `--article` 转发均缺失；两个车道的 `--execute` 路径都只有 `copy_risk` 一道闸。

**修复：** ① `src/article.rs` 新增共用 `article_ai_generated(path)`（读文件并解析 frontmatter，读不到 / 解析失败按 false）、`ai_declaration_warning(platform)` 与 `ai_declaration_refusal(platform)`，统一预演警告与硬拒口径。② `src/twitter_publish.rs`：`TwitterPublishOptions` / `TwitterReport` 新增 `#[serde(default)] ai_generated`，`render_text` 追加警告，`run_twitter_publish` 在 `validate_media_exist` 与浏览器之前硬拒（AI 拒绝排在文案高危词之前，`--probe` 只读放行）。③ `src/youtube/plan.rs`：`CheckedPlan` 新增 `ai_declaration_required`，`VideoPlan::check()` 由 `self.article` 读 frontmatter 并在 `warnings` 追加警告；`src/youtube/cli.rs::run_upload_capture` 在 `video_copy_risk_refusal` 之前硬拒（早于读凭据 / 开浏览器）。④ `src/app_syndicate.rs`：新增 `twitter_ai_declaration_gate`，在 `run_twitter_publish_command` 与 `execute_twitter` 里先于 `twitter_copy_risk_gate` 调用并透传 `ai_generated`；`youtube_argv` 用 `resolve_article_path` 把解析后的 `--article` 透传给 YouTube 车道。⑤ `src/help.rs`、`docs/COMMANDS*.md`、`README*.md`、`docs/PLATFORM_RULES_ZH.md` 同步说明。

**防复发：** ① 拒绝顺序固定为「AI 声明 → 文案高危词 → 台账 / 凭据 → 浏览器」，每条车道都用一条同时带高危词与 `ai_generated: true` 的测试锁住「错误信息不含广告法高危词」；② `publish-all` 不仅是入口转发，还要核对每个子命令的参数透传清单（本次 `youtube_argv` 漏了 `--article`）；③ 共用 frontmatter 读取与警告 / 拒绝文案，避免各平台文案漂移；④ `--probe` 只读探测不拒，避免挡住诊断路径。

**证据：** 新增 8 条测试：`article::tests::article_ai_generated_reads_frontmatter_and_defaults_false_for_missing_or_unflagged`、`twitter_publish::tests::dry_run_ai_declaration_warns_and_carries_field`、`twitter_publish::tests::execute_refuses_ai_declaration_before_high_risk_copy_risk`、`app_syndicate::tests::twitter_publish_command_refuses_frontmatter_ai_declaration_before_copy_risk`、`publish_all_twitter_refuses_frontmatter_ai_declaration`、`youtube_upload_dry_run_warns_on_frontmatter_ai_declaration`、`youtube_upload_command_refuses_frontmatter_ai_declaration_before_copy_risk`、`publish_all_youtube_refuses_frontmatter_ai_declaration`；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** 只认 frontmatter `ai_generated: true`（`twitter-publish` / `youtube upload` 都没有 `--ai` 参数），文件缺失按 false；未真机复测拒绝路径（门禁在过台账 / 读凭据 / 开浏览器之前，纯本地判定）；YouTube 预演只在 `warnings:` 段警告、不往 JSON 加 `ai_generated` 字段，X 报告带 `ai_generated=true`；X 无官方 AI 声明勾选框，需人工自行标注；`src/copy_risk.rs` 未改，未跑变异测试。

### 2026-12-25 抖音文章直发车道不读 frontmatter `ai_generated`：`douyin-article --execute` 照常开浏览器填表

**现象：** AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）落盘时强制写 frontmatter `ai_generated: true`；小红书长文与各离线包都已消费这个声明，但抖音「文章」直发车道 `douyin-article <article.md> --execute` 与 `publish-all --douyin-article --execute` 只重扫文案高危词、不读 `ai_generated`：AI 写的文章预演无 AI 警告、报告无 `ai_generated`，`--execute` 照常打开浏览器填表（加 `--confirm-publish` 还会点发布），`publish-all` 同样放行。

**根因：** `build_plan` 只从 `front` 取 title / digest / tags，从未读 `front.ai_generated`；`DouyinArticleReport` 没有 `ai_generated` 字段；`run_douyin_article` 的 `--execute` 路径只有 `execute_copy_risk_gate` 一道闸。

**修复：** ① `src/douyin_article.rs`：`DouyinArticleReport` 新增 `#[serde(default)] pub ai_generated: bool`，`PreparedPlan` 新增 `ai_generated: bool`；新增 `article_ai_generated_warning` / `execute_ai_declaration_gate`；`build_plan` 读 `front.ai_generated`，为真时往 `warnings` 追加一条警告；`report_from` 改收 `&PreparedPlan` 并把 `ai_generated` 写进报告；`run_douyin_article` 在 `if !opts.execute` 之后、`execute_copy_risk_gate` 之前调 `execute_ai_declaration_gate`（`Preflight`），预演照常返回 `passed=true`。② `src/help.rs`：`douyin-article` 新增 AI 声明 note，`publish-all` 的直发车道 note 补 `--douyin-article` 同门禁。③ 测试：`douyin_article::tests::frontmatter_ai_declaration_warns_on_preview_and_refuses_execute_before_browser`、`ai_refusal_takes_precedence_over_copy_risk_refusal`、`app_syndicate::tests::publish_all_douyin_article_refuses_frontmatter_ai_declaration_before_browser`。

**防复发：** ① 每个读 Markdown 文章、会打开浏览器发布的直发车道都要在 `build_plan` 读 `front.ai_generated`，并钉住「预演警告 + JSON 顶层 `ai_generated` + `--execute` 硬拒 + AI 拒绝优先于文案高危词拒绝」四条断言；② 拒绝顺序与小红书长文一致：AI 声明 → 文案高危词 → 浏览器；③ `publish-all` 直发车道复用同一个 `run_douyin_article`，测总控入口保证不旁路。

**证据：** 上述 3 条新增测试；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** 只认 frontmatter `ai_generated: true`（`douyin-article` 没有 `--ai` 参数）；未真机复测拒绝路径（门禁在开浏览器之前，纯本地判定）；未覆盖正文里手写的「本文由 AI 生成」文字；`src/copy_risk.rs` 未改，未跑变异测试。

### 2026-12-25 公众号文章车道不读 frontmatter `ai_generated`：`ship --ai` + `auto_publish` 会直接群发 AI 声明内容

**现象：** `push` / `publish --target wechat-draft` / `ship` 此前只消费广告法高危词，不看文章 frontmatter `ai_generated: true`；`ship --ai` 润色后写回 `ai_generated: true` 再推送，`[wechat] auto_publish` 开启且账号非 personal 时建完草稿就 `free_publish` 自动群发，没有任何警告或拒绝；草稿路径也不会提醒人工在后台勾选平台「AI 生成」内容声明。公众号是 AI 声明门禁里唯一没有消费 frontmatter 的文章车道。

**根因：** `push_wechat_draft_with_client` / `update_draft_with_client` / `ship_article` 只调用 `auto_publish_copy_risk_gate` 或 `copy_risk_gate_suffix`；`push_browser::push_article_cookie` 只拼 `copy_risk_warning_suffix`；没有任何函数读 `Frontmatter.ai_generated`。草稿 API 写不进 AI 声明字段，所以门禁只能落在「自动群发」这一下：草稿路径只能提醒人工发表时勾选。

**修复：** `src/push.rs` 新增 `auto_publish_ai_declaration_gate`（frontmatter `ai_generated: true` 且 `auto_publish_active(cfg)` 时返回 `AppError::BuildFailed`）、`ai_declaration_warning_line`（声明 AI 时返回提醒行，否则空串）与 `ai_declaration_gate_suffix`；`push_wechat_draft_with_client` 先调 AI 闸再调 `copy_risk_gate_suffix` 并把提醒拼进输出；`update_draft_with_client` 与 `push_browser::push_article_cookie` 追加提醒行；`ship_article` 在 `auto_publish_copy_risk_gate` 之前调用 AI 闸（生成封面 / 换 token 之前）。`publish --target wechat-draft` 与 `publish-all` 公众号路径复用 `push` / `ship`，自动覆盖。

**防复发：** ① 任何「AI 写作命令会写进 frontmatter 的字段」都必须在每条文章发布车道有消费点；② 拒绝顺序固定为「AI 声明 → 文案高危词 → 台账 → 网络/浏览器」，`ship --ai` 的既有测试要断言错误信息提到 AI 声明，锁住顺序；③ 没有文章输入的贴图车道（`wechat-image` / `publish-tupian`）明确写进文档边界，别假装覆盖。

**证据：** 新增 5 条测试：`push::tests::pipeline::auto_publish_ai_declaration_gate_only_fires_for_non_personal_auto_publish`、`push::tests::pipeline::push_refuses_auto_publish_ai_declaration_before_any_request`、`push::tests::pipeline::draft_only_push_warns_on_ai_declaration_without_refusing`、`push::tests::pipeline::update_draft_warns_about_ai_declaration_without_refusing`、`ship::tests::ship_refuses_ai_declaration_before_cover_or_network`；`ai_workflow::tests::ship_ai_article_writes_ai_mark_before_ship_gate` 加强断言。全量 `cargo nextest run --all-features` 数字见 `PROGRESS.md` 本轮条目。边界：未真机复测拒绝路径（纯本地判定，拒绝发生在换 token / 生成封面之前）；`wechat-image` / `publish-tupian` 贴图车道没有文章输入，未加 `--ai`。

### 2026-12-25 视频号包没有 `ai_declaration_required` 字段：`channels-publish --execute` 仍会自动填表发布 AI 声明内容

**现象：** `channels-package` / `channels-image-post` 此前没有 `--ai`，`compliance.json` 不记录 AI 声明；`channels-publish --execute` 只读 `copy_risk`，AI 生成内容打出的视频号包预演无警告、`--execute` 照常开浏览器上传 / 填表 / 点发表。抖音 / 快手 / B 站 / 小红书 / 长文车道都已有硬拒，视频号是 AI 声明门禁的最后一个缺口；`package-all --ai` 也只把 `shared.ai_generated` 传给其它四个平台，视频号包拿不到。

**根因：** `ChannelsPackageOptions` / `ChannelsImagePostOptions` 没有 `ai_generated` 字段；`ChannelsPublishPlan` 只映射 `copy_risk_high`；`run_channels_execute` 只有 `execute_copy_risk_gate` 一道闸；`package_all::build_one` 的 `PackagePlatform::Channels` 分支未传 `shared.ai_generated`。

**修复：** ① 打包侧：`ChannelsPackageOptions` / `ChannelsImagePostOptions` 新增 `ai_generated: bool`，`build_package` 写 `compliance.json.ai_declaration_required`；视频包 README SOP 在 AI 声明时补第 7 步，图文包在 `manual_review_required` 补「内容含 AI 生成成分，发布时已勾选视频号平台的 AI 声明」；`render_text` 在 AI 声明包多一行提示（非 AI 包输出逐字节不变）。② CLI：`Command::ChannelsPackage` / `Command::ChannelsImagePost` 加 `--ai`（`.flag("--ai", …)`），usage / help notes 同步；`app_content_commands::run_channels_package_command`、`app::run` 的 `ChannelsImagePost` 分支与 `package_all::build_one` 透传 `ai_generated`（`package-all --ai` 与文章 frontmatter `ai_generated: true` 同源进视频号包）。③ 发布侧：`ChannelsPublishPlan` 新增 `ai_declaration_required: bool`，`plan_from_package` 读 `compliance["ai_declaration_required"].as_bool().unwrap_or(false)`（旧包缺字段按 false），新增 `pub fn ai_declaration_warning` 与 `fn execute_ai_declaration_gate`；`run_channels_execute` 先调 AI 闸再调 `execute_copy_risk_gate`（AI 拒绝排在文案高危词之前）；`channels_publish_plan_text` 在 AI 声明包多打印 `warning:` 一行，`--json` 的 `plan` 自动带该字段；`publish-all` 视频号路径经 `plan_from_package` + `run_channels_execute` 走同一道闸。④ 测试：新增 3 条并扩展 `package_all` 断言，同步 `cli` 基准表（`--ai` 行、Debug 形状）。

**防复发：** ① 打包端写进包的任何合规标记都必须在所有消费它的发布车道有读取点，并配「预演警告 + `--execute` 硬拒 + 旧包缺字段按 false」三类断言；② 拒绝顺序固定为「AI 声明 → 文案高危词 → 台账 → 浏览器」，与小红书 / 长文 / 抖音 / 快手 / B 站一致；③ 新增平台打包选项时，`package-all` 的转发清单与测试枚举要一起改，不能只改单平台命令；④ `--ai` 与文章 frontmatter `ai_generated: true` 在 `package-all` 同源，视频号包不能单独漏掉。

**证据：** 新增 3 条测试：`channels_package::tests::ai_declaration_is_written_into_readme_and_text`、`channels_image_post::tests::ai_declaration_is_recorded_and_listed_in_readme`、`channels_publish::tests::ai_declaration_required_warns_on_preview_and_refuses_execute_before_copy_risk`（含旧包缺字段默认 false、AI 拒绝优先于 `copy_risk`）；`package_all::tests::article_frontmatter_ai_declaration_flows_into_every_package` 与 `explicit_flags_override_publish_copy_and_forward_ai_music` 补 `channels-image-post/compliance.json` 断言；`cli` 基准表同步，全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** `channels-package` / `channels-image-post` 的 `--ai` 只接受显式 flag，没有 `--article` 入口、不从文章 frontmatter 继承（`package-all` 读文章 frontmatter 并转发）；未真机复测（门禁在开浏览器之前，纯本地判定）；旧包无字段按 false 不误拒；`--json` 输出形状只在 `plan` 多一个字段、文本输出在非 AI 包保持原格式；`src/copy_risk.rs` 未改，未跑变异测试。

### 2026-12-24 已推草稿从待发清单里消失，且 `moonpub health` 在旧文章 HTML 上 panic

**现象：** 用户问「factseal 相关那篇是不是没发布」。统一台账（`moonpub publish-status factseal-intro`）只记到微信 `package_ready`（media_id 100020904，无 url），其余七个平台 `not_published`——确实没发。但两个本该提醒人的入口同时失效：① `moonpub health` 扫到旧文章 `ready/gzh-tools-roundup-2026.html`（2026-09 遗留）时在 `blank_between_inline_tags` 里 panic（`byte index 12071 is not a char boundary … inside '材'`），整次巡检中断；② 修掉 panic 后 `moonpub status` 已显示 factseal-intro `[ready] 100020904`，`health` 的「已推送、未发表」清单仍是空的——这篇文章推送成功（`ready`）后又被重新渲染，`status.jsonl` 最后一行变成 `rendered`，`health` 拿日志最后一行直接比 `"ready"`，把待发稿抹掉了；③ 该文章包连同图片落在仓库根 `ready/`（历史阶段目录，已被 `.gitignore` 忽略），而 `status` / `health` 只扫 `Articles/`，它从待发布矩阵里「看不见」。

**根因：** ① `src/layout_audit.rs` 取报错摘要用固定字节回退 `idx.saturating_sub(24)` 直接切片，正文是中文（3 字节/字）时落进字符中间就 panic——MSRV 1.88 没有 `floor_char_boundary`，全仓其它诊断切片刻意用 `char_indices()` / `is_char_boundary` 绕开，这一处漏了；② `src/health.rs` 判「待发」用 `status::last_status_by_slug`（日志最后一条）直接比 `"ready"`，而 `moonpub status` 的展示走 `effective_status_for_stage`（日志叠加所在目录与 `media_id` 的文件事实），两处口径不一致：推送后再渲染一次（`render` 追加 `rendered`）就让待发稿从 health 消失；③ 文章包落在 `Articles/` 之外时 `status` / `health` 本就不扫描，属操作归位问题，不是代码缺陷，但同样是「矩阵失真」的来源。

**修复：** ① `src/layout_audit.rs::blank_between_inline_tags` 把 24 字节回退改成沿 `is_char_boundary` 向前收边界；新增回归 `layout_audit_catches_blank_text_node_with_cjk_before_it`（先确认无修复时 panic、修复后转绿）；② `src/status.rs` 提出 `pub fn effective_status_for_article(article, latest, media_id) -> Option<String>`，复用 `effective_status_for_stage` 的同一份判据；`src/health.rs` 待发判定改用它，并保留 `statuses.contains_key(slug)` 这道闸——目录是 ready、有 `media_id` 但日志里压根没这个 slug 的老稿（`gzh-tools-roundup-2026`）不猜为待发；③ 新增 `health::tests::a_ready_draft_rerendered_is_still_waiting` 与 `health::tests::a_ready_dir_file_without_a_status_record_is_not_guessed_as_waiting`；④ 把 factseal 包（22 个文件）从根 `ready/` 归位到 `Articles/ready/`，`moonpub status` 显示 `[ready] 100020904`、`moonpub health` 的待发清单恢复为 1 篇（factseal-intro）。

**防复发：** ① 诊断/报错摘要的切片一律走字符边界；② 「某篇现在停在哪一步」只留一份判定（`effective_status_for_article`），展示与巡检都调用它，别一处读原始日志、一处读目录 + media_id；③ 待发判据仍是「日志有记录且生效状态为 ready」，不放开成「有 media_id 就算」；④ 文章工作目录统一走 `Articles/`，`status` / `health` 不跨根扫描是既有设计。

**证据：** `layout_audit::tests::layout_audit_catches_blank_text_node_with_cjk_before_it`、`health::tests::a_ready_draft_rerendered_is_still_waiting`、`health::tests::a_ready_dir_file_without_a_status_record_is_not_guessed_as_waiting`；既有 `health::tests::a_draft_recorded_as_ready_and_never_published_is_waiting` / `a_media_id_alone_does_not_make_a_draft_waiting` / `a_published_article_is_not_waiting` 保持通过；`moonpub health` 在仓库真实数据上不再 panic，输出「已推送、未发表 1 篇 factseal-intro media_id=100020904」；全量 `cargo nextest run --all-features` **3407 passed / 2 skipped**。**边界：** 只证明本地状态矩阵恢复（谁推过、谁没发），不证明微信后台草稿箱内容是最新的——factseal 的 md 在推送（21:54）后 22:12 又渲染过一次，发表前需先 `moonpub update-draft Articles/ready/factseal-intro.md` 同步草稿；未真机复测草稿箱与后台发表；未跑变异测试。

### 2026-12-22 YouTube 上传车道报「已发布」实为私享草稿：背景页同名单选吃掉点击，相对路径文件不可读

**现象：** 发布《AI 写代码太快之后，数学证明突然值钱了》30s 竖屏 Shorts 时，`moonpub youtube upload --headed --execute` 首轮在 Studio 报「Studio 报错：文件不可读 / 找不到或无法读取你的文件」；改传绝对路径重跑后日志显示视频 id `Mx00u8g_2kQ`、「已通过页面发布，字段回读一致」，统一台账写入 `YouTube 已发布 · 2026-12-22 11:47 UTC · https://youtu.be/Mx00u8g_2kQ`。但匿名访问 `https://www.youtube.com/watch?v=Mx00u8g_2kQ` 返回 `"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Private video"}`，Studio 编辑页显示「此视频处于草稿状态 / 编辑草稿」「已保存为私享视频」，标题仍是文件名派生的「AI写代码太快之后数学证明突然值钱了 竖屏30s」、说明为空、受众「此视频是面向儿童的内容吗？」未回答（与 2026-12-21 复盘第 9 条 20 号视频私享草稿同型）。

**根因：** ① `src/youtube/browser.rs::set_files` 传给 CDP `DOM.setFileInputFiles` 的是 `checked.plan.file.to_string_lossy()`（可能是相对路径），Chrome 进程按自己的 cwd 解析 → 文件不可读。② `Staged::confirmed()` 的判据只有 `publish_clicked && video_id.is_some() && problem.is_empty()`，并不验证视频真的公开：受众单选用 JS `.click()` 对 Polymer 模型无效（`isTrusted=false`），向导留在详细信息步骤就退出，被当成发布成功。③ 向导打开后，背景编辑页与 `ytcp-uploads-dialog` 弹窗内各有一组同名 `tp-yt-paper-radio-button[name="VIDEO_MADE_FOR_KIDS_NOT_MFK"]`，两者 `getClientRects().length > 0` 都「可见」；`document.querySelectorAll` 先命中的是背景那一组，即便用 CDP `page.click` 可信点击，落点也是 `tp-yt-iron-overlay-backdrop.opened` 遮罩（`document.elementFromPoint` 证实），点击被吃掉、`aria-checked` 仍为 false。此外 `ytcp-uploads-dialog` 自身 `getBoundingClientRect()` 高度是 0（内层 `tp-yt-paper-dialog#dialog` 才是 fixed 定位），按「宿主 rect 有高度才算弹窗可见」判会误判成弹窗不存在。

**修复：** 本轮不改 `src/`，用临时 Rust example（chromiumoxide，复用同一 `~/.config/moonpub/youtube-chrome-profile` 与启动参数）打开 `https://studio.youtube.com/video/Mx00u8g_2kQ/edit`：① 点 `#action-1`「编辑草稿」打开上传向导；② 只用弹窗内 `#title-textarea #textbox` / `#description-container #textbox`（contenteditable）执行 `execCommand('insertText')` 写标题与说明并回读；③ 所有选择器限定到 `ytcp-uploads-dialog` 内，先 `scrollIntoView({block:'center',behavior:'instant'})` 再取 rect，用 `page.click(Point)` 可信点击「不，内容不是面向儿童的」，回读 `aria-checked` false→true；④ 逐步可信点击 `#next-button` 走过详细信息 → 视频元素 → 检查（显示「检查时间比平时长，但仍在检查中」仍可继续）→ 公开范围；⑤ 弹窗内选 `PUBLIC`（回读 `PUBLIC:true`）后点 `#done-button`。截图显示「视频发布时间 / 发布于 2026年12月22日」、分享链接 `https://youtube.com/shorts/Mx00u8g_2kQ`，背景编辑页公开范围显示「公开」。

**防复发：** ① 浏览器车道注入文件前必须 `canonicalize()` 成绝对路径，别把相对路径交给 Chrome。② 「上传成功 / 台账 published」绝不等于公开可见：必须匿名读回（`https://www.youtube.com/oembed?url=...&format=json` 返回 HTTP 200 且标题正确，或 watch 页 `playabilityStatus.status=OK` / 不再含 `reason:"Private video"`）才算发布完成；代理出口触发 `Sign in to confirm you're not a bot` 是 bot 验证，与私享不同，要另找匿名出口或换判据。③ 弹窗类页面找控件必须把作用域限定到前台弹窗容器（`ytcp-uploads-dialog`），不能文档级 `querySelector`；且点击后要回读控件状态（`aria-checked`/`innerText`）确认真的生效，不能只看点击调用没报错。④ 不要用宿主元素高度判断 Polymer 弹窗是否存在（内层 `tp-yt-paper-dialog` 是 fixed），查子节点（标题/按钮）可见性。⑤ 一次性排障工具用 Rust（临时 example）并写完删除，不留在 `examples/`。

**证据：** 匿名 `curl -x http://127.0.0.1:7890 -A '<Chrome UA>' 'https://www.youtube.com/watch?v=Mx00u8g_2kQ'` 改前 `"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Private video"...}`；向导日志 `fill={"title":"AI 写代码太快之后，数学证明突然值钱了","desc_len":420}`、`kids_before={"name":"VIDEO_MADE_FOR_KIDS_NOT_MFK","checked":false}` → `kids_clicked=true` → `kids_after={...,"checked":true}`、`visibility_reached_at=3`、`radio_state={"PUBLIC":true,"UNLISTED":false,"PRIVATE":false}`、`click_done=true`；编辑页截图显示「发布于 2026年12月22日」与公开范围「公开」；匿名 `GET https://www.youtube.com/oembed?url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3DMx00u8g_2kQ&format=json` HTTP 200，`title=AI 写代码太快之后，数学证明突然值钱了`、`author_name=Paxon Qiao`、`thumbnail_url=https://i.ytimg.com/vi/Mx00u8g_2kQ/hqdefault.jpg`；`moonpub publish-status` 的 YouTube 行已是 `published · https://youtu.be/Mx00u8g_2kQ`，与实际公开一致。**边界**：`src/youtube/browser.rs` 本轮未改（`set_files` 未 canonicalize、`click_first_visible` 未限定弹窗、`confirmed()` 未校验公开），临时 example 与 `target/yt-*` 证据已删除。**后续已按上述防复发逐项修复落进 `src/youtube/browser.rs`，见补记一。**

**补记一（同日，修复落进代码并补测试）：** ① **修复**：`absolute_video_path` 在 `set_files` 注入前 `std::fs::canonicalize`（缺失/不可读报「视频文件不可读（<路径>）：<错误>」）；新增常量 `UPLOAD_DIALOG_SCOPE = &["ytcp-uploads-dialog"]` 与共享 JS 片段 `SCOPE_SNIPPET`（`scopeRoots` 空 scope 返回 `[root]`、`pickVisible` 穿透 `shadowRoot` 并跳禁用/不可见、`pickScoped`），向导内所有等待/点击/回读都带这个作用域；`click_target_js` 先 `scrollIntoView` 再取 `getBoundingClientRect`，用 `document.elementFromPoint` 校验命中（`hit===el || el.contains(hit) || hit.contains(el)`）通过才返回 `{x,y}`，否则返回空串让车道显性失败；`option_checked_js` 读 `aria-checked==='true'` / `el.checked===true` / 内部 radio·checkbox 返回 `'1'`/`'0'`/`''`，`select_option` 已选直接通过，否则最多 3 轮「可信点击 + `wait_until_checked` 5×300ms 回读」，仍不生效返回中文 `Err`；`advance_to_visibility` 等待与 `#next-button` 都限弹窗作用域；`advance_wizard` 把闸门 `PublishGate::Hold` 提前到儿童向之前、依次选儿童向 / 走步骤 / 选可见性 / 点 `#done-button`；`Staged.visibility_confirmed` 作为第四证进入 `confirmed()`（`publish_clicked && video_id.is_some() && problem.is_empty() && visibility_confirmed`）。② **回执**：`src/youtube/cli.rs::browser_receipt` 成功 detail 改为「已通过页面发布，视频 id <id>（字段与可见性回读一致）」；有 `video_id` 但 `!visibility_confirmed` 时仍停在 `Execution::PackageReady` 并在 detail 追加「；可见性未确认（可能是私享草稿）」。③ **测试**：新增 `absolute_video_path_resolves_relative_and_missing_files`、`click_script_is_scoped_and_checks_the_hit_point`、`checked_script_reads_the_scope_and_aria_state`、`visible_count_script_honours_the_scope`、`checked_flag_only_accepts_one`；`published_needs_id_clean_fields_and_a_click` 补第四个条件（可见性 false 不算），`needs_hold_covers_every_unconfirmed_shape` 补 `missing_visibility`，`browser_receipt_needs_id_and_clean_fields` 补「可见性未确认」分支（断言 `Execution::PackageReady`）；`cargo nextest run --all-features -E 'test(youtube)'` 137 passed。④ **文档**：`src/help.rs` 的 youtube note 与 overview 行数上限（103→104，核实 `feedback`/`mcp-config`/`xhs-longform`/`douyin-article` 四个新增命令）、`docs/COMMANDS.md`、`docs/COMMANDS_ZH.md` 的浏览器车道与验证边界段同步，都写明「决策函数与脚本形状有单测，CDP 调用序列仍无自动化测试，失败显性停在 `package_ready`」。⑤ **门禁**：`cargo fmt --all -- --check`、严格 clippy `-D warnings`、`cargo nextest run --all-features` **3169 passed / 2 skipped**、`./scripts/check-clean.sh` 通过（`3387` 个生产函数 / 28 笔在册债，表头与 `[[debt]]` 数一致；`app.rs::run` / `cli.rs::parse_command` / `publish.rs::step_test` 三笔降账已 `--bless` 校准；`advance_wizard` 让 `upload_async` 回到 100 行内，未新增债）、`./scripts/check-invariants.sh` **89 条**、`./scripts/check-gates.sh` **14 道**、`git diff --check` 干净。**防复发落点**：以后 Studio 前端改版（选择器/弹窗容器/状态属性变化）由 `select_option` / `elementFromPoint` / 四证 `confirmed()` 把它变成显性失败与 `package_ready` 回执，而不是静默记成 `published`；校准时仍按本条的同一套流程（真机探针 → 限定弹窗作用域 → 点击命中校验 → 回读状态 → 四证）更新常量。**边界**：修复后未在真实 Studio 再跑一遍完整 `moonpub youtube upload --execute`（今日那条视频是私享草稿经手工 CDP 补完向导后公开的，匿名 oEmbed 200 见上文）；CDP 调用序列仍无自动化测试；浏览器车道仍只填标题/说明，tags 未接。

**补记二（2026-12-25 收编主线）：** 原 PR #579 为 67 文件混合大 PR，与主线多处冲突；本轮仅把尚未进主线的 YouTube 浏览器车道修复（`src/youtube/browser.rs`、`src/youtube/cli.rs`、`help.rs` 与 COMMANDS 口径）单独抽出成独立分支合入，`MOONPUB_YOUTUBE_ALLOW_PUBLIC` 沿用主线既有闸门未改语义。原补记一里的测试数/门禁条数是 12-22 当时的实测值，非本分支实测。

### 2026-12-25 抖音 / 快手 / B 站包写了 `ai_declaration_required` 却没人消费：发布侧照常开浏览器填表与传图

**现象：** `douyin-package --ai`、`kuaishou-package --ai` 与 `bili_package`（含 `package-all --ai` 与文章 frontmatter `ai_generated: true`）早已在 `checks.json` 写入 `ai_declaration_required=true`，但 `douyin-publish --execute`、`kuaishou-publish --execute` 与 `publish-all --bili-package --execute` 从不读这个字段：AI 生成的图文包预演没有警告，`--execute` 照常开浏览器填表 / 传图，只受文案高危词与台账闸门约束；小红书侧已有硬拒，抖音 / 快手 / B 站成了缺口。

**根因：** `ai_declaration_required` 当时只在 `src/xhs.rs` 被消费；`DouyinPlan` / `KuaishouPlan` / `LoadedBiliPackage` 只从 checks 读了 `copy_risk` 与 `passed`，没有映射 AI 字段；`--execute` 闸门里也只有一个 `execute_copy_risk_gate`。

**修复：** ① `src/douyin_publish.rs` 与 `src/kuaishou_publish.rs`：`DouyinPlan` / `KuaishouPlan` 新增 `ai_declaration_required: bool`，`plan_from_package` 读 `checks["ai_declaration_required"].as_bool().unwrap_or(false)`（旧包缺字段按 false），新增 `pub fn ai_declaration_warning(required) -> Option<String>` 与 `fn execute_ai_declaration_gate(plan) -> Result<(), String>`；`run_douyin_publish` / `run_kuaishou_publish` 在 `if execute` 内先调 AI 闸再调 `execute_copy_risk_gate`（AI 拒绝优先于文案高危词拒绝），预演与 `--probe` 仍照常返回计划、不翻 `passed`。② `src/bili_package.rs`：`LoadedBiliPackage` 新增 `pub(crate) ai_declaration_required: bool`，`load_package` 同源读取；`src/app_syndicate.rs::bili_argv` 在 copy_risk 闸之前加 `if args.execute && loaded.ai_declaration_required` 硬拒（在 `bili images --execute` 传图之前）。③ `run_douyin_publish_command` / `run_kuaishou_publish_command` 文本输出在该字段为真时多打印一行 `警告：…`（无警告时与原格式逐字节一致）；`--json` 输出形状不变。④ `src/help.rs` notes 与 `docs/COMMANDS*.md`、`docs/PLATFORM_RULES_ZH.md`（§2.1 / §3.4 / §3.5 / §3.6 / 变更记录）、`README*` 同步。

**防复发：** ① 打包端写进 `checks.json` 的每个合规标记都必须在所有消费它的发布车道有对应读取点：`xhs` 已有先例，新增标记时逐车道登记消费方并配测试（预演警告 + `--execute` 硬拒 + 旧包缺字段按 false）；② 拒绝顺序固定为「AI 声明 → 文案高危词 → 台账 → 浏览器 / 传图」，与小红书 / 长文车道一致；③ `--declare 内容为AI生成` 这类平台表单选项不豁免硬拒（自动化不能替 AI 内容勾声明并自动发布），只能人工发布。

**证据：** 新增 5 条测试：`douyin_publish::tests::ai_declaration_required_warns_on_preview_and_refuses_execute_before_copy_risk`、`kuaishou_publish::tests::ai_declaration_required_warns_on_preview_and_refuses_execute_before_copy_risk`、`bili_package::tests::load_package_reads_ai_declaration_required_from_checks`、`app_syndicate::tests::bili_package_refuses_ai_declaration_only_when_executing`、`app_syndicate::tests::douyin_and_kuaishou_publish_commands_warn_ai_preview_and_refuse_execute`；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** 视频号包目前仍无 `ai_declaration_required` 字段（`channels-package` / `channels-image-post` 只有清单提醒），本片不改；未做真机复测（门禁在开浏览器 / 传图之前，纯本地判定）；旧包无该字段按 false 不误拒；`--declare 内容为AI生成` 不豁免；`src/copy_risk.rs` 未改。

### 2026-12-25 小红书写长文没有站外导流守卫：正文里的裸域名与联系方式能直接进 `--execute`

**现象：** `xhs-longform`（以及 `publish-all --xhs-longform`）此前只有 AI 声明与 `copy_risk` 两道硬拒，不检查站外导流 / 联系方式：标题、描述、话题或清洗后的正文里写 `github.com/...`、`https://...`、`加微信`、`扫码`、`电话`、`+86` 等，预演照常 `passed=true`、`--execute` 照常过台账并打开浏览器往小红书「写长文」里导入——而 2026-12-22 的发布事故已经证明小红书会把裸域名按站外导流判违规，图文包车道（`xhs_package::forbidden_hits` + `bare_domains`）拦得住的东西在长文车道直接穿过。

**根因：** `xhs-longform` 不走离线合规包，没有 `checks.json.forbidden_hits` 这道预检；`xhs_package::FORBIDDEN` 又是私有词表，且含地域隐私词（陈家坡 / 鄠邑 / 西安 / 陕西省）与「公众号」等主题词，直接套到长文会把正常讲公众号排版的文章误杀，所以长文车道当时两道门禁都没接。

**修复：** ① `src/xhs_longform.rs` 新增 `XhsLongformDiversionFinding { word, origin }`、`LONGFORM_DIVERSION_TERMS`（扫码 / 加我 / 加微信 / 微信号 / 私聊 / 私信 / 二维码 / vx / `http://` / `https://` / `www.` / 电话 / 手机号 / `+86`）与 `scan_longform_diversion`：标题、非空描述、每个话题、清洗后正文四路，大小写不敏感匹配词表，并叠加共享的 `crate::bare_domains::bare_domain_hits`（`站外域名（github.com）`，`.md`/`.mp4`/`Node.js`/`v1.0` 不误报），同 `word@origin` 只记一次；② `XhsLongformReport` 加 `#[serde(default)] diversion_hits`，预演照常 `passed=true`，多一条警告；③ `run_xhs_longform` 在 `--execute` 顺序上排在 `longform_ai_generated_refusal` 与 `longform_copy_risk_refusal` 之后、`check_longform_ledger` 与 `cdp::run` 之前调 `longform_diversion_refusal` → `XhsLongformError::Preflight`（`AppError::BuildFailed { step: "xhs-longform" }`），无 `--allow-terms` 豁免；④ `src/help.rs` 的 `xhs-longform` notes、`docs/COMMANDS*.md`、`docs/PLATFORM_RULES_ZH.md`（§2.1 / §3.3 / 变更记录）、`docs/XHS_PUBLISH_ZH.md`（§2 / §5 / §6）、`README*` 同步。

**防复发：** ① 每个能真发的车道都必须有站外导流守卫；走离线包的车道靠 `checks.json.forbidden_hits`，不走包的车道（长文、推文、视频备注等）要显式调共享的 `bare_domains` 检测加自己的联系方式词表；② 词表不能跨车道直接复粘：面向作者讲运营 / 排版的文章会自然提到「公众号」，拿图文包那套含「公众号」与地域隐私词的 `FORBIDDEN` 套上去就是误杀，长文用独立词表并写注释说明为什么不共用；③ 预演不能因合规命中翻 `passed`（与 `copy_risk` / AI 声明同一取舍），硬拒归 `--execute` 且在过台账 / 读凭据 / 开浏览器之前。

**证据：** 新增 4 条测试：`xhs_longform::tests::scan_longform_diversion_covers_every_field_and_bare_domains`、`xhs_longform::tests::diversion_hits_warn_on_preview_and_refuse_execute_before_ledger_or_browser`、`xhs_longform::tests::clean_longform_body_has_no_diversion_hits`、`app_syndicate::tests::publish_all_xhs_longform_refuses_body_diversion_links_before_browser`；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** 词表是行为启发式不是平台判据，没做真机复测；无 `--allow-terms` 豁免；不含「公众号」与地域隐私词；不改 `src/copy_risk.rs`。

### 2026-12-25 图文包不读文章 AI 声明：`xhs-package` / `package-all` 给 AI 写作产物打出的包 `compliance.json.ai_generated` 仍是 `false`

**现象：** AI 写作命令已给产物写 frontmatter `ai_generated: true`，`xhs-longform` 读它并在 `--execute` 前硬拒；但图文包入口只认 `--ai`：`xhs-package <archive> --article index.md` 与 `package-all article.md` 在文章带 `ai_generated: true` 时打出的包 `compliance.json.ai_generated=false`、每篇 `checks.json.ai_declaration_required=false`、README 也没有 AI 声明清单，`xhs-publish --execute` 于是把 AI 生成的图文当人工内容照常自动发布。

**根因：** `src/xhs_package.rs::build_package` / `build_video_package` 只把 `opts.ai_generated`（CLI `--ai`）写进包，虽已读取 `--article` 正文用于日期与图注事实，却从未解析它的 frontmatter；`src/package_all.rs::resolve_shared` 同样只透传 `args.ai_generated`，`manifest.inputs.ai_generated` 与抖音 / 快手 / B 站包对文章级声明一无所知。

**修复：** ① `src/xhs_package.rs` 新增 `effective_ai_generated(flagged, article_md) = flagged || parse_frontmatter(article_md).ai_generated`，`build_package`（图文 / 卡片）与 `build_video_package` 都用它替代 `opts.ai_generated`，`compliance.json.ai_generated`、每篇 `checks.json.ai_declaration_required`、README 的 AI 声明条目三处同源；README 文案把来源写为「`--ai` 或文章 frontmatter `ai_generated: true`」；② `src/package_all.rs::resolve_shared` 读文章正文并算同一表达式，`SharedInputs.ai_generated` 传给小红书包与抖音 / 快手 / B 站包，并写进 `manifest.json` 的 `inputs.ai_generated`；③ `src/help.rs` 的 `xhs-package` / `xhs-publish` / `package-all` notes、`docs/COMMANDS*.md`、`docs/PLATFORM_RULES_ZH.md`（§2.1 / §3.3 / 变更记录）、`docs/XHS_PUBLISH_ZH.md`、`README*` 同步。

**防复发：** ① 同一个合规声明在文章级 frontmatter 上有了真源，所有会产出发布物或合规包的入口（图文 / 卡片 / 视频包、五平台 `package-all`）都必须读它，不能只认新加的 CLI flag；② `--article` 已在打包器里被读取用于日期事实，声明解析应搭同一份文件读取，而不是另找路径或让作者重复传 `--ai`；③ `--ai` 仍保留为显式覆盖，方向为 `flag || frontmatter`，不反向。

**证据：** 新增 3 条测试：`xhs_package::tests::article_frontmatter_ai_declaration_marks_the_photo_package`、`xhs_package::tests::video_package_inherits_article_frontmatter_ai_declaration`、`package_all::tests::article_frontmatter_ai_declaration_flows_into_every_package`；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** `xhs-package` 只在给了 `--article` 时才有 frontmatter 源（不猜文章路径）；`package-all` 只读文章本身；视频号包仍无 `ai_declaration_required` 字段（本轮不改）；手改删掉声明或改 `false` 仍由作者负责；未真机复测（都是本地离线包，硬拒仍在 `xhs-publish --execute` 预检阶段）。

### 2026-12-25 AI 写作管线产物不带 AI 声明：`write` / `polish` / `expand` / `draft-from-inbox` / `ship --ai` 生成的文章可绕过 `xhs-longform` 门禁

**现象：** `xhs-longform` 已按 frontmatter `ai_generated: true`（或 `--ai`）在 `--execute` 前硬拒，但声明全靠人手写：`moonpub write`、`draft-from-inbox`（含 `intake-* --draft`）、`polish`、`expand`、`ship --ai` 落盘的文件没有这个字段；把这篇文章直接交给 `xhs-longform --execute` 或 `publish-all --xhs-longform --execute`，会被当成人工内容照常自动发布。AI 生成声明最不该依赖模型自报或用户记忆。

**根因：** 声明门禁只在「读」的一侧（`Frontmatter.ai_generated`），「写」的一侧（`src/ai_workflow.rs` 的五个落盘点）没有对应约束；`write` / `draft_from_inbox` 走 `src/draft.rs` 写盘，`polish` / `expand` / `ship_ai_article` 走 `write_article_content`，没有统一入口保证每条路径都写声明。

**修复：** ① `src/article.rs` 新增 `mark_ai_generated(md: &str) -> String`：空白内容原样返回（保留 `write_article_content` 的空回复闸门），保留 BOM 与前导空白；无 frontmatter 时前置 `---\nai_generated: true\n---\n\n`；已有 frontmatter 时把已有 `ai_generated:` 行强制改 `true`（`false` 被改回、重复标记幂等），缺则追加；② `src/ai_workflow.rs` 在 `write_article`、`draft_from_inbox`、`polish_article`、`expand_article`、`ship_ai_article` 五处落盘前调用它；`photo-vision`（`add_photo_vision_to_inbox`）只追加核对段、不改文章归属，保持不变；③ `src/help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / `XHS_PUBLISH_ZH.md` / README* 同步。

**防复发：** ① 合规门禁的「读」与「写」必须成对：有 `ai_generated` 门禁就检查所有 AI 产物落盘点是否都写入声明，不能只在消费端判；② 声明由工具写入而非模型回复自报，且已有 `false` 必须被覆盖，幂等；③ 空内容必须原样穿过标记函数，不能让「补声明」把空回复变非空绕过落盘闸门；④ 新增 AI 写作/润色入口时同步接入 `mark_ai_generated`。

**证据：** 新增 9 条测试：`article::tests::mark_ai_generated_inserts_declaration_into_existing_frontmatter`、`article::tests::mark_ai_generated_overrides_false_and_is_idempotent`、`article::tests::mark_ai_generated_prepends_frontmatter_keeps_bom_and_passes_blanks_through`、`ai_workflow::tests::write_article_marks_generated_article_as_ai_generated`、`ai_workflow::tests::draft_from_inbox_marks_draft_as_ai_generated`、`ai_workflow::tests::polish_article_marks_rewritten_file_as_ai_generated`、`ai_workflow::tests::expand_article_keeps_original_frontmatter_and_marks_ai_generated`、`ai_workflow::tests::ship_ai_article_writes_ai_mark_before_ship_gate`、`ai_workflow::tests::write_article_output_trips_xhs_longform_ai_gate`（端到端断言 `run_xhs_longform` 预演 `ai_generated=true` 并警告、`--execute` 返回 `Preflight`）；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。

**边界：** 只覆盖上述五条落盘路径（`humanize` 离线规则、`photo-vision` 不动）；`xhs-package` 当时不读 frontmatter `ai_generated`（随后已补，见本节上一条）、`publish-all` 仍无 `--ai` 参数；手改删掉声明或改写 `false` 由作者负责，工具无法证明文章非 AI 生成。

### 2026-12-25 小红书长文直发没有 AI 声明门禁：`xhs-longform --execute` 对 AI 生成内容照发

**现象：** 小红书图文包（`xhs-package --ai` → `xhs-publish` 硬拒）与 Skill 上传都补齐合规门禁后，长文直发仍是空白：`xhs-longform <article.md> --execute` 与 `publish-all --xhs-longform --execute` 共用 `run_xhs_longform`，既没有 `--ai` 参数也不读 frontmatter；AI 生成的文章在预演不警告，`--execute` 照常导入并点发布。平台 2026-03 治理公告明确禁止 AI 生成内容自动发布。

**根因：** `XhsLongformOptions` 与 `Frontmatter` 都没有 AI 标记字段；`run_xhs_longform` 在预演早退之后只判 `copy_risk` 高危词；`publish-all --xhs-longform` 没有独立 flag 入口，如果只加 CLI flag，批量车道就无法声明。

**修复：** ① `src/article.rs`：`Frontmatter.ai_generated` 加 `parse_yaml_bool`（只认 `true` / `yes` / `1`，忽略大小写；`false` / 空 / 拼错算未声明，方向不能反）并加解析测试；② `src/xhs_longform.rs`：usage 加 `[--ai]`，`XhsLongformOptions.ai_generated` / `PreparedPlan.ai_generated` / `XhsLongformReport.ai_generated`（`#[serde(default)]`），`build_plan` 取 `opts.ai_generated || front.ai_generated`，新增 `longform_ai_generated_warning` / `longform_ai_generated_refusal`；预演仍 `passed=true` 并多一条警告，`--execute` 在 `!opts.execute` 早退之后、`check_longform_ledger` 与 `cdp::run` 之前返回 `XhsLongformError::Preflight`（落 `build_failed`，step `xhs-longform`），且排在 `copy_risk` 拒绝之前；③ `src/cli.rs`：`Command::XhsLongform.ai_generated` 与 `--ai` flag、golden 更新；④ `src/app_syndicate.rs`：独立命令透传 `--ai`，`publish-all --xhs-longform` 不新增 flag、靠 frontmatter 继承；⑤ `src/help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / `XHS_PUBLISH_ZH.md` / README* 同步。

**防复发：** ① 同一平台多条发布车道（图文包 / 长文 / Skill 上传）的 AI 声明门禁必须逐条覆盖，不能以为图文包拦了长文就拦了；② 批量车道没有专属 flag 时用文章级 frontmatter 做声明入口，让独立命令与 `publish-all` 共用同一份 `build_plan` 读取逻辑，避免两处各判一套；③ 布尔声明只能接受明确真值，`false` 与拼写错误按未声明处理并保持保守方向；④ 预演必须提示、硬拒只在 `--execute` 且过台账 / 开浏览器之前，AI 拒绝优先于 `copy_risk` 拒绝。

**证据：** 新增 6 条测试：`article::tests::frontmatter_ai_generated_flag_only_accepts_truthy_spellings`、`xhs_longform::tests::ai_declaration_flag_warns_on_preview_and_refuses_execute_before_ledger_or_browser`、`xhs_longform::tests::frontmatter_ai_declaration_drives_the_same_gate_for_both_lanes`、`xhs_longform::tests::ai_refusal_takes_precedence_over_copy_risk_refusal`、`app_syndicate::tests::xhs_longform_command_warns_dry_run_and_refuses_ai_declared_execute_before_browser`、`app_syndicate::tests::publish_all_xhs_longform_refuses_frontmatter_ai_declaration_before_browser`；`cli` golden 补 `--ai`；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。**边界：** 只认显式声明（`--ai` 或 frontmatter `ai_generated: true`），当时不自动给 AI 写作管线产物打标（随后已补，见本节上一条）、不让 `xhs-package` 读 frontmatter、也不给 `publish-all` 加 `--ai`；未真机复测拒绝路径（拒绝发生在过台账与开浏览器之前）；不改 `src/copy_risk.rs`。

### 2026-12-25 并行测试临时目录撞名：`temp_root` 只靠时钟纳秒在 macOS 微秒精度下共用目录

**现象：** 覆盖率插桩并行跑全量 `cargo nextest run --all-features` 时，`radar::suggest` 两条同前缀 `temp_root("suggest-history")` 测试偶发读到另一个测试写入的内容（失败输出里是半截 `{not json`）；单独跑通过、`NEXTEST_TEST_THREADS=1` 串行也不复现。前几个发布侧合规切片的 `evidence record` 只能靠 `NEXTEST_TEST_THREADS=1` 绕开。

**根因：** `src/lib.rs::test_helpers::temp_root` 用 `SystemTime::now().duration_since(UNIX_EPOCH).as_nanos()` 拼目录名；macOS 上 `SystemTime` 实际只有微秒精度，同一微秒内并发调用得到同一个纳秒值、`create_dir_all` 又对已存在目录返回成功，两条测试便共用了一个目录。

**修复：** `src/lib.rs::test_helpers::temp_root` 在时间戳之外加 `std::process::id()`（区分并发进程）与进程内 `static AtomicU64` 自增序号（区分同一时钟刻度内的并发线程），目录名变为 `moonpub-{name}-{pid}-{nanos}-{seq}`；新增 `tests::temp_root_is_unique_across_parallel_callers` 起 32 个线程取同名 `temp_root` 并断言路径互不重复、目录存在后清理。

**防复发：** 测试临时目录的唯一性不能依赖时钟精度；需要并发安全时用进程内原子计数器 + pid，并在测试里直接起并发线程把「不会撞名」钉住，而不是只靠一次全量跑通过。

**证据：** `cargo nextest run --all-features -E 'test(temp_root_is_unique_across_parallel_callers) | test(radar::suggest)'` 42 passed；全量并行 `cargo nextest run --all-features` 与 `./scripts/evidence.sh record` 结果见 `evidence.json`。**边界：** 不处理同 pid 跨进程重启且恰好同纳秒同序号的极端巧合（概率可忽略）；不清理历史残留目录。

### 2026-12-25 小红书 Skill 上传不读 copy_risk：`xhs-skill-upload --execute` 对名称/简介/介绍带极限词照发

**现象：** 小红书图文包 / 长文、视频号、抖音/快手、B 站、公众号、X（推特）与 YouTube 都补齐发布侧 `copy_risk` 硬拒后，小红书 RedSkill 上传仍是同平台内最后一个空白：`xhs-skill-upload --execute` 会打开创作中心上传 zip 并点击「发布Skill」，但表单里的 Skill 名称、简介、详细介绍带「国家级」「行业第一」「最佳」时照样提交；预演报告既不警告也不列命中。

**根因：** `src/xhs_skill.rs` 只校验字段长度 / 标签白名单 / 包装大小与 `SKILL.md`，从未引用 `src/copy_risk.rs`；`SkillUploadReport` 也没有 `copy_risk_high` 字段。

**修复：** ① `src/xhs_skill.rs` 新增 `SkillCopyRiskFinding{word,origin}`、`scan_skill_copy_risk`（Skill 名称 / 简介 / 详细介绍走 `copy_risk::scan_plain`，origin 为 `name` / `intro` / `details`，只收 `Level::High`、同 `word@origin` 去重）、`list_skill_copy_risk_findings`（最多列 5 条）、`skill_copy_risk_warning` / `skill_copy_risk_refusal`；`PreparedSkill` 与 `SkillUploadReport` 携带 `copy_risk_high`（JSON 带 `#[serde(default)]`），`prepare` 把警告并入 `warnings` 供预演打印；`run_xhs_skill_upload` 在预演早退之后、`cdp::run` 打开浏览器之前遇命中返回 `SkillUploadError::Preflight(reason)`，经既有 `map_xhs_skill_upload_error` 落成 `AppError::BuildFailed{step:"xhs-skill-upload"}`（`build_failed_next_step` 原本就有该映射）；② `src/help.rs` 的 `xhs-skill-upload` notes 加 1 条纯英文说明；③ 同步 `docs/COMMANDS*.md`、`docs/PLATFORM_RULES_ZH.md`（§2.1 / §3.3 / 变更记录）与 `README*`。场景标签只能从页面 8 个固定值里选，已由 `normalize_tags` 白名单拦住，不另扫。

**防复发：** 同平台的内容上传同样属于发布侧，只要 `--execute` 会把用户写的文字公开提交，就必须与平台发布命令共用同一 `copy_risk::Level::High` 口径；硬拒挂在打开浏览器之前的唯一入口，预演警告与执行硬拒读同一份 `prepare` 结果，避免预演没提、真跑才拦。

**证据：** 新增 4 条测试：`xhs_skill::tests::copy_risk_scan_covers_name_intro_and_details_deduped`、`xhs_skill::tests::copy_risk_listing_truncates_after_five_and_reports_total`、`xhs_skill::tests::dry_run_warns_on_copy_risk_and_execute_refuses_before_browser`、`app_syndicate::tests::xhs_skill_upload_command_warns_on_dry_run_and_refuses_high_risk_before_browser`；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。**边界：** 只扫表单可见文案（名称 / 简介 / 详细介绍），zip 内其他文件内容与 `notice` 级不拦；未真机 `--execute` 复测拒绝路径（拒绝发生在打开浏览器之前）；不改 `src/copy_risk.rs`（未跑变异测试）。

### 2026-12-24 YouTube 发布侧不读 copy_risk：`youtube upload --execute` 与 publish-all YouTube 车道对极限词照传

**现象：** 小红书图文包 / 长文、视频号、抖音/快手、B 站、公众号与 X（推特）都补齐发布侧 `copy_risk` 硬拒后，YouTube 是最后一个空白：`youtube upload --execute`（API 与浏览器两条车道）与 `publish-all --youtube-video ... --execute` 共用 `src/youtube/cli.rs::run_upload_capture`，在换 token 上传 `videos.insert` 或打开 Studio 上传页之前不扫描文案，`--title` / `--desc` / `--tag` 带「行业第一」「国家级」「最佳」照样传上去。

**根因：** `src/youtube/` 只做文件 / 魔数 / 标题与描述长度 / 标签总长校验，从未引用 `src/copy_risk.rs`；预演 `warnings:` 段也不列命中，用户没有改文案的入口。

**修复：** ① `src/youtube/plan.rs` 新增 `VideoCopyRiskFinding{word,origin}`、`CheckedPlan.copy_risk_high`、`scan_video_copy_risk`（标题 / 非空描述 / 每个非空标签走 `copy_risk::scan_plain`，origin 为 `title` / `desc` / `tags`，只收 `Level::High`、同 `word@origin` 去重；浏览器车道虽只填标题与描述，计划层按 API 全部字段统一扫描）、`list_video_copy_risk_findings`（最多 5 条 `word@origin`）、`video_copy_risk_warning` / `video_copy_risk_refusal`；`VideoPlan::check()` 计算命中并把它并入 `warnings`（预演 `render_preview` 自动印出 `warnings:` 段）；② `src/youtube/cli.rs::run_upload_capture` 在 `is_dry_run` 早退之后、`run_api_upload`（读凭据换 token）/ `run_browser_upload`（开浏览器）之前对命中返回 `AppError::BuildFailed{step:"youtube"}`，独立命令与 `publish-all` 的 `execute_youtube` 汇入同一入口自动继承；③ `src/protocol/error.rs::build_failed_next_step` 增 `"youtube" => "moonpub youtube upload <video.mp4> --title <title>"`（不带 `--execute` 的预演重跑零副作用），并在 `a_local_build_failure_never_borrows_the_browser_playbook` 补断言；④ `src/help.rs` 的 youtube notes 加 1 条纯英文说明；⑤ 同步 COMMANDS*.md / PLATFORM_RULES_ZH.md / README*。

**防复发：** ① 有官方 API 与浏览器两条车道的平台，在汇合后的唯一入口（`run_upload_capture`）统一硬拒，不要只在其中一条车道加；② 预演警告由 `check()` 写入同一份 `warnings`，执行前凭 `copy_risk_high` 硬拒，预演说过的和真跑拦的必须是同一份扫描结果；③ 继续只读复用 `copy_risk::Level::High` 与 `scan_plain`，不改 `src/copy_risk.rs` 词表与排除坐标。

**证据：** 新增 5 条测试：`youtube::plan::tests::copy_risk_scan_covers_title_description_and_tags_deduped`、`youtube::plan::tests::copy_risk_listing_truncates_after_five_and_reports_total`、`youtube::cli::tests::copy_risk_warns_on_dry_run_and_refuses_execute_before_any_upload`、`app_syndicate::tests::execute_youtube_refuses_high_risk_copy_as_build_failed`、`app_syndicate::tests::youtube_upload_command_refuses_high_risk_copy_before_upload`（并补 `protocol::error::tests::a_local_build_failure_never_borrows_the_browser_playbook` 的 `youtube` 断言）；全量 `cargo nextest run --all-features` 计数见 `evidence.json`。**边界：** 只扫标题 / 描述 / 标签三处文字，视频画面内文字与 `notice` 级不拦；未真机 `--execute` 复测拒绝路径（拒绝发生在读凭据与开浏览器之前）；不改 `src/copy_risk.rs`（未跑变异测试）。

### 2026-12-24 X（推特）发布侧不读 copy_risk：`twitter-publish --execute` 与 publish-all X 车道对极限词照发

**现象：** 小红书图文包 / 长文、视频号、抖音/快手、B 站与公众号都补齐发布侧 `copy_risk` 硬拒后，X（推特）仍是最后一条空白：`twitter-publish --execute` 与 `publish-all --twitter-text / --twitter-text-file --execute` 都走 `src/twitter_publish.rs::run_twitter_publish`，在打开 x.com 发帖框点发布前不扫描文案，`--text` / `--text-file` 带「行业第一」「国家级」照样发出去。

**根因：** `src/twitter_publish.rs` 只做加权字数、媒体数量 / 混放与文件存在校验，从未引用 `src/copy_risk.rs`；预演报告也没有列出命中，用户没有改文案的入口。

**修复：** ① `src/twitter_publish.rs` 新增 `TweetCopyRiskFinding{word,origin}`、`scan_tweet_copy_risk`（解析后的推文文字走 `copy_risk::scan_plain(text, "text")`，只收 `Level::High`、同 `word@origin` 去重）、`tweet_copy_risk_warning` / `tweet_copy_risk_refusal`；`TwitterReport` 增 `#[serde(default)] copy_risk_high` 与文本警告行；`run_twitter_publish` 在预演报告写命中并警告、`--execute` 在 `validate_media_exist` 后、建 tokio runtime / 开浏览器之前硬拒；② `src/app_syndicate.rs` 新增 `twitter_copy_risk_gate`，`run_twitter_publish_command`（过台账前）与 `execute_twitter`（publish-all X 车道）共用，命中以 `AppError::BuildFailed{step:"twitter-publish"}` 返回，浏览器 / 台账拒绝仍按原口径走 `PlatformAutomationFailed`；③ `src/protocol/error.rs::build_failed_next_step` 增 `"twitter-publish" => "moonpub twitter-publish --text <text>"`（不带 `--execute` 的预演重跑零副作用），并在 `a_local_build_failure_never_borrows_the_browser_playbook` 补断言；④ `src/help.rs` 的 twitter-publish notes 加一条纯英文说明；⑤ 同步 COMMANDS*.md / PLATFORM_RULES_ZH.md / README*。

**防复发：** ① 只要平台车道能真实外发（独立命令与 `publish-all` 两处入口），就必须在开浏览器 / 过台账之前重扫将要发出的文字；② `copy_risk` 是只读复用，不复制词表也不改 `src/copy_risk.rs`；③ 新平台接入时按同一 `scan_plain` / `scan_markdown` + 只收 `Level::High` + 预演警告 / 执行硬拒的口径落地。

**证据：** 新增 5 条测试：`twitter_publish::tests::scan_tweet_copy_risk_keeps_only_high_levels_and_dedupes`、`twitter_publish::tests::dry_run_reports_copy_risk_high_and_warns_without_refusing`、`twitter_publish::tests::execute_refuses_high_risk_text_before_opening_browser`、`app_syndicate::tests::execute_twitter_refuses_high_risk_copy_as_build_failed`、`app_syndicate::tests::twitter_publish_command_refuses_high_risk_copy_before_ledger_or_browser`；`protocol::error::tests::a_local_build_failure_never_borrows_the_browser_playbook` 补 `twitter-publish` 下一步断言；全量 `cargo nextest run --all-features` **3372 passed / 2 skipped**。**边界：** 只扫推文文字，图片内文字与 `notice` 级不拦；未真机 `--execute` 复测拒绝路径（拒绝发生在开浏览器前，不触发 x.com 改版风险）；不改 `src/copy_risk.rs`（未跑变异测试）。

### 2026-12-24 小红书长文发布侧不读 copy_risk：`xhs-longform --execute` 对极限词照发

**现象：** 小红书图文包发布侧（#629 / #631）、视频号（#632）、抖音/快手（#633）、B 站（#634）与公众号（#636）都补齐发布侧 `copy_risk` 硬拒后，小红书「写长文」链路仍是空白：`xhs-longform <article.md> --execute` 与 `publish-all --xhs-longform --execute` 共用 `run_xhs_longform`，在过台账、打开浏览器导入 `.md` 并点发布之前不检查文案，标题 / 描述 / 话题 / 清洗后正文带「行业第一」「最佳」照样发出去；同一篇长文是用户被处罚平台上的另一条独立发布车道。

**根因：** `src/xhs_longform.rs` 从未引用 `copy_risk`；`build_plan` 只校验标题计长、描述+话题 ≤ 1000 字符、清洗后正文不残留 `:::`；`run_xhs_longform` 在预演早退后就检查台账并启动 CDP，与文案合规无关。`xhs-publish` 的门禁只挂在图文包 `note.md` 上，长文直发根本不经过 `xhs-package`。

**修复：** ① `src/xhs_longform.rs` 新增 `XhsLongformCopyRiskFinding{word,origin}`、`XhsLongformReport.copy_risk_high`（`#[serde(default)]`）、`PreparedPlan.copy_risk_high`，以及 `push_longform_copy_risk_finding` / `collect_longform_high_risk` / `scan_longform_copy_risk`（标题、非空描述、每个话题走 `scan_plain`，origin 分别为 `title` / `desc` / `tags`；清洗后正文——也就是要导入编辑器的同一份 Markdown——走 `scan_markdown`；只收 `Level::High`，同 `word@origin` 只记一次）、`list_longform_copy_risk_findings`（最多 5 条 `word@origin`）、`longform_copy_risk_warning` / `longform_copy_risk_refusal`；② `build_plan` 构造 plan 前计算命中，`report_from` 改收 `&PreparedPlan`；③ `run_xhs_longform` 预演仍返回 `passed=true` 但多一条警告并在 JSON `copy_risk_high[]` 列出；`--execute` 在 `!opts.execute` 早退之后、`check_longform_ledger` 与 `cdp::run` 之前遇非空命中即返回 `XhsLongformError::Preflight`（`map_xhs_longform_error` 映射为 `build_failed`，step `xhs-longform`），`notice` 级只警告；`publish-all --xhs-longform` 走同一入口自动继承；④ `src/protocol/error.rs::build_failed_next_step` 增 `xhs-longform` → `moonpub xhs-longform <article.md>` 并在 `a_local_build_failure_never_borrows_the_browser_playbook` 补断言；⑤ 同步 `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / README。

**防复发：** ① 同一平台可能有多条互不经过的发布车道（图文包 vs 解长文导入），门禁要挂在“真正把文字送出去的入口”上，而不是只挂在打包器或图文包发布器上；② 直发链没有 `checks.json` 可抄，必须在 `build_plan` 当场重扫将发出的每个字段，且正文要扫清洗后的同一份文本（与 `xhs-publish` 共用 `copy_risk::Level::High` 与 `scan_plain` / `scan_markdown`），词表和阈值改一处不漂；③ 预演必须能看到命中（警告 + `copy_risk_high[]`），硬拒只发生在 `--execute` 且台账 / 浏览器之前，`notice` 级永不拦。

**证据：** 新增 4 条测试：`xhs_longform::tests::scan_longform_copy_risk_covers_title_desc_tags_and_cleaned_body_only_high_levels`（断言恰好 3 条：`第一@title`、`最佳@tags`、`最佳@body:L3`；desc 的「最好」与围栏内「行业第一」不入名单）、`xhs_longform::tests::build_plan_collects_high_risk_and_preview_warns_without_refusing`、`xhs_longform::tests::execute_refuses_high_risk_before_ledger_or_browser`、`xhs_longform::tests::notice_level_words_do_not_enter_longform_copy_risk`；全量 `cargo nextest run --all-features` 见 `evidence.json`。**边界：** 只扫文字（标题 / 描述 / 话题 / 清洗后正文），正文里被移除的图片内文字、封面与导入后渲染的文字仍靠人工；`notice` 级不拦；未真机复测 `--execute` 拒绝路径（拒绝发生在过台账与开浏览器之前，单测覆盖到 `Preflight` 错误为止）；不改 `src/copy_risk.rs`，词表与扫描规则不变。

### 2026-12-24 公众号发布侧不读 copy_risk：自动群发、贴图 --publish 与 publish-tupian 对极限词照发

**现象：** 小红书（#629 / #631）、视频号（#632）、抖音/快手（#633）、B 站（#634）都补齐发布侧 `copy_risk` 硬拒后，公众号链路仍是空白：`push` / `ship` 只在 `preflight` 里看过 `copy_risk`（且只警告）；`wechat_auto_publish` + verified/service 账号建完草稿就自动 `free_publish`；`wechat-image --publish` 直接群发贴图；`publish-tupian` 只核验预览回执，标题带「全网第一」「最佳」也能走上后台点发表。

**根因：** `copy_risk` 只接进五个平台包/发布车道，公众号 `src/push.rs`、`src/ship.rs`、`src/push_browser.rs`、`src/wechat_image.rs`、`src/publish.rs` 从未引用它；`auto_publish` 只看账号类型开关，贴图发表只看预览回执与 24 小时防重。

**修复：** ① `src/push.rs` 新增共享 helper：`WechatCopyRiskFinding{word,origin}`、`scan_article_copy_risk`（生效标题 `wechat_title` + 非空 `digest` 用 `scan_plain`，正文用 `scan_markdown`，只收 `Level::High`、按完整结构去重）、`auto_publish_active`、`auto_publish_copy_risk_gate`（`auto_publish` 生效且非 personal 且命中 high 时返回 `AppError::BuildFailed`，在换 token 前）、`copy_risk_warning_line` / `copy_risk_gate_suffix` / `copy_risk_warning_suffix`；② `push_wechat_draft_with_client` 在 `draft_title` 后、`access_token()` 前调 gate，草稿路径结果追加 warning，auto-publish 条件改用 `auto_publish_active`；`update_draft_with_client` 只警告不拒；`src/push_browser.rs` 的 cookie 推送加 warning 后缀（cookie 车道从不自动群发，auto-publish 条件也改 `auto_publish_active`）；③ `src/ship.rs::ship_article` 读 md 后立刻 `auto_publish_copy_risk_gate(&cfg, &md, "ship")?`，在生成封面与任何网络请求之前拒；④ `src/wechat_image.rs` 新增 `newspic_copy_risk_high`（`--title` + 截断到 20_000 的 `--text`）、`image_post_copy_risk_gate`（`--publish` 才拒，`step: "wechat-image"`）、`ImagePostOutcome.copy_risk_high`、`text_report` warning、`json_report` `copy_risk_high[]`，`run_image_post` 在 `client_from_config` 前、`run_image_post_with` 在 `check_images` 后 token 前调 gate；`local_draft_copy_risk(dir,title)` 扫描 `.moonpub/wechat-image/*.json` 里同标题留档草稿的标题+正文；⑤ `src/publish.rs` 新增 `publish_tupian_copy_risk_gate_in` / `publish_tupian_copy_risk_gate`，`publish_tupian` 在标题校验后、预览回执检查与开浏览器之前拒；`src/app.rs` 把 `Command::PublishTupian` arm 搬进 `run_publish_tupian_command`，gate 报错映射为 `AppError::BuildFailed{step:"publish-tupian"}`（避免落进 `PushFailed`/wechat-health），`run` 行数 584→563；⑥ `src/protocol/error.rs::build_failed_next_step` 增 `push` / `ship` / `wechat-image` / `publish-tupian` 映射到各自 `moonpub help <command>`，并在 `a_local_build_failure_never_borrows_the_browser_playbook` 补断言；⑦ `clean.toml` 同步账面（`run` 563、`push_wechat_draft_with_client` 112、`push_wechat_draft_cookie` 149，后两项 net -1 并更新 why）；顺手把 `src/whitelist_runtime.rs` 两处 `.err().expect(..)` 改 `expect_err(..)`，修复 rustc 1.100 新 clippy lint `err_expect` 在 main 上已红的严格 clippy；⑧ 同步 `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / README。

**防复发：** ① 自动群发（`wechat_auto_publish`）与显式 `--publish` / 点发表是真实外发动作，必须在换 token / 生成封面 / 开浏览器之前重扫文案；草稿路径（`push` / `update-draft` / cookie 推送 / `wechat-image` 默认）只警告，让人先改文案手动发；② `publish-tupian` 只给标题没有正文时也不能只扫标题——本地 `.moonpub/wechat-image` 留档草稿正文要重扫合并；③ 判定复用 `copy_risk::Level::High` 与 `scan_plain` / `scan_markdown`，`auto_publish_active` 与 cookie 路径共用同一判据，避免「开关分支两处各写一遍」漂移。

**证据：** 新增 12 条测试：`push::tests::pipeline::scan_article_copy_risk_covers_title_digest_and_body_only_high_levels`、`push::tests::pipeline::auto_publish_copy_risk_gate_only_fires_for_non_personal_auto_publish`、`push::tests::pipeline::push_refuses_auto_publish_high_risk_before_any_request`、`push::tests::pipeline::draft_only_push_warns_on_high_risk_without_refusing`、`push::tests::pipeline::update_draft_warns_about_high_risk_copy_without_refusing`、`ship::tests::ship_refuses_auto_publish_high_risk_before_cover_or_network`、`wechat_image::tests::publish_refuses_high_risk_title_before_any_request`、`wechat_image::tests::draft_only_warns_on_high_risk_body_and_json_lists_it`、`wechat_image::tests::notice_level_words_do_not_block_publish`、`wechat_image::tests::run_image_post_refuses_publish_before_credentials`、`wechat_image::tests::local_draft_copy_risk_matches_title_and_rescans_content`、`publish::tests::publish_tupian_gate_refuses_high_risk_title_and_local_draft_body`；`wechat_whitelist_contract::wechat_image_default_appsecret_flow_stays_unchanged` 同步 key 列表并断言 `copy_risk_high == []`；全量 `cargo nextest run --all-features` **3362 passed / 2 skipped**。**边界：** 只扫文字（标题/摘要/正文/贴图 `--title`/`--text`/本地留档草稿），图片内文字靠人工；`notice` 级不拦；`preflight` 仍只警告不拦；未真机复测 `--publish` / `publish-tupian` 拒绝路径；不改 `src/copy_risk.rs`（词表与扫描规则不变，未跑变异测试）。

### 2026-12-24 B 站发布侧不读 copy_risk：三条写命令与离线包车道对极限词照发

**现象：** 小红书（#629 / #631）、视频号（#632）、抖音/快手（#633）都做了发布侧 `copy_risk` 硬拒后，B 站仍是空白：`bili_package` 的 `checks.json` 没有 `copy_risk` 段；`bili submit --execute`、`bili images --execute`、`bili article --execute` 与 `publish-all --bili-package <dir> --execute`（取道 `bili images --execute`）在读凭据/上传之前不检查文案，标题、简介、标签、动态正文或专栏正文带「行业第一」「最佳」也会被真正发出去。

**根因：** `copy_risk` 此前只接进四个平台链路；`src/bili/` 三条写命令与 `src/bili_package.rs` 从未引用它，`validate` / `prepare` 只校长度、图与文件存在；即便只看包内 `checks.json`，旧包、手改 `text.txt` 同样逃得过（与小红书 #631 同一个坑）。

**修复：** ① `src/bili/mod.rs` 新增共享 `CopyRiskFinding{word, origin}`、`collect_high_copy_risk`（只收 `Level::High`、按完整结构去重）与 `list_copy_risk_findings`（前 5 条 `word@origin`）；② `src/bili/image_post.rs` / `publish.rs` / `article.rs` 各自重扫将发出的文案（`images` 动态正文 `scan_markdown`；`submit` 标题/非空简介/非空标签 `scan_plain`；`article` 标题 `scan_plain` + 正文 `scan_markdown`），`render_plan` 预演多印 `warning:` 行；`execute_copy_risk_gate` 返回 `AppError::BiliApi{code:0,..}`；`run()` 内也再调一次 gate 防绕过；③ `src/bili/cli.rs` 三条写命令只在 `is_dry_run` 早退后、`account_for`（读凭据/碰网络）之前调 gate，`notice` 级不入硬拒名单；④ `src/bili_package.rs` 写非阻断 `checks.json.copy_risk`（与返回汇总，不翻 `passed`），`load_package` 用 `collect_copy_risk_high(checks, text)` 合并记录与重扫 `text.txt` 的 high hits（旧记录保守保留）；⑤ `src/app_syndicate.rs::bili_argv` 的 package 分支只在 `args.execute` 时对 `loaded.copy_risk_high` 拒（预演仍能看 `--explain`）；⑥ 同步 `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / README。

**防复发：** ① “能自动发布/直发”的平台横向门禁表要逐个收尾——B 站三条互不经过的写车道（视频、图文动态、专栏）和离线包入口都要各挂一次；② 打包记录不能只信 `checks.json`，发布端必须独立重扫真正送出的文案并按 `word+origin` 去重；③ 所有接入方共用 `copy_risk::Level::High.label()` 与 `scan_plain`/`scan_markdown`，阈值与词表改一处不漂。

**证据：** 新增 `bili::image_post::tests::render_plan_warns_about_high_risk_copy_only`、`bili::image_post::tests::run_refuses_high_risk_copy_before_uploading_anything`、`bili::publish::tests::copy_risk_high_is_rescanned_from_title_desc_and_tags`、`bili::article::tests::prepare_rescans_title_and_body_for_high_risk_copy`、`bili::cli::tests::execute_refuses_high_risk_copy_before_credentials_or_network`、`bili_package::tests::copy_risk_warns_without_blocking_the_package`、`bili_package::tests::load_package_merges_recorded_and_rescanned_copy_risk`、`app_syndicate::tests::bili_package_refuses_high_risk_copy_only_when_executing`（共 8 条；全量 `cargo nextest run --all-features` **3350 passed / 2 skipped**）。**边界：** 只扫文字（`submit` 的标题/简介/标签、`images` 动态正文、`article` 的标题/正文、`bili_package` 的 `text.txt`），视频画面、封面图内文字仍靠人工；未真机复测 `--execute` 拒绝路径；公众号 `preflight` 仍未接发布侧硬拒；不改 `src/copy_risk.rs`，词表与扫描规则不变。

### 2026-12-24 抖音 / 快手发布侧不读 copy_risk：checks.json 无该段，自动发布对极限词照发

**现象：** 小红书（#629 / #631）与视频号（#632）都做了发布侧 `copy_risk` 硬拒后，抖音与快手仍是空白：`douyin-package` / `kuaishou-package` 的 `checks.json` 没有 `copy_risk` 段；`douyin-publish <pkg> --execute`、`kuaishou-publish <pkg> --execute` 直接开浏览器填表，`douyin-article <article.md> --execute` 连打包都不经过，标题 / 摘要 / 正文 / 话题或 caption 带「行业第一」「最佳」也会被真正发出去。

**根因：** `copy_risk` 此前只接进小红书与视频号两条链；抖音 / 快手打包器与三条发布/直发链从未引用它。`douyin-publish` / `kuaishou-publish` 的 `plan_from_package` 只校验 schema / `publish_action == none` / `passed == true` / 标题长度，`douyin-article` 的 `build_plan` 只校验长度与文件存在，都与「广告法文案合规」无关；即便只信打包期产物，旧包、手改 `caption.txt` 或 `manifest.json` 标题同样绕得过（与小红书 #631 同一个坑）。

**修复：** ① `src/douyin_package.rs` / `src/kuaishou_package.rs` 在 `checks.json`（与返回汇总）写非阻断 `copy_risk`（`src/copy_risk.rs::json_block` 扫 `caption.txt`），不翻 `passed`；② `src/douyin_publish.rs`：`DouyinCopyRiskFinding{word,origin}`、`DouyinPlan.copy_risk_high`，`collect_copy_risk_high` 先收 `checks.json.copy_risk.hits` 里 `high-risk` 记录，再独立扫 `caption.txt`（`scan_markdown`）与首行不等于标题时的 `title`（`scan_plain`），按 `word+origin` 去重（旧记录保守保留）；`run_douyin_publish` 在 preview 早退后、`cdp::run` 前仅 `execute` 调 `execute_copy_risk_gate`；③ `src/kuaishou_publish.rs` 同形，`validate_package` 改返回 `(manifest, checks)`，重扫 `description`，gate 在 `is_preview_run` 早退后、开浏览器前；④ `src/douyin_article.rs`：`DouyinArticleCopyRiskFinding`、`DouyinArticlePlan.copy_risk_high`，`collect_copy_risk_high(title, summary, body, tags)` 按标题 → 摘要 → 正文（`scan_markdown`）→ 话题顺序扫描并推 warning，`run_douyin_article` 在 `!opts.execute` 早退后调 gate（归 `DouyinArticleError::Preflight`），`notice` 级一律只警告；⑤ `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / README / `clean.toml` 同步。

**防复发：** ① 合规门禁表（AI 声明、copy_risk 硬拒）在「能自动点发布 / 不经过打包直发」的平台之间要横向补齐——`douyin-article` 这种直发链没有 `checks.json` 可抄，必须在 `build_plan` 当场重扫；② 打包记录与重扫必须按 `word+origin` 去重，改干净文案但未重打包时旧记录保守保留；③ 打包器与发布端共用 `copy_risk::json_block` 与 `Level::High.label()`，形状和阈值改一处不会漂。

**证据：** 新增 `douyin_package::tests::copy_risk_warns_without_blocking_the_package`、`kuaishou_package::tests::copy_risk_warns_without_blocking_the_package`、`douyin_publish::tests::plan_rescans_title_and_caption_and_dedupes_recorded_copy_risk`、`kuaishou_publish::tests::plan_rescans_description_and_dedupes_recorded_copy_risk`、`douyin_article::tests::build_plan_rescans_copy_and_gates_execute`（围栏代码里的词不算、notice 只警告）；全量 `cargo nextest run --all-features` **3342 passed / 2 skipped**。**边界：** 只扫 `caption.txt` / `description` / 标题 / 摘要 / 正文 / 话题，图片与卡片内文字仍靠人工；未真机复测 `--execute` 拒绝路径；B 站、公众号 `preflight` 仍未接发布侧硬拒；不改 `src/copy_risk.rs`，词表与扫描规则不变。

### 2026-12-24 视频号发布侧不读 copy_risk：compliance.json 没有这一段，自动发布对极限词照发

**现象：** 小红书两片（#629 / #631）都做了发布侧 `high-risk` 硬拒后，视频号仍是空白：`channels-package` / `channels-image-post` 的 `compliance.json` 只有导流违规与 `overall_passed`，没有 `copy_risk` 段；`channels-publish <pkg> --execute` 直接开浏览器填表、点发表，文案或短标题带「行业第一」「最佳」也会被真正发出去。

**根因：** `copy_risk` 此前只接进小红书打包器与 `preflight`；视频号两条打包链和发布链从未引用它。`channels-publish` 的 `plan_from_package` 只校验 schema / `publish_action == manual` / `overall_passed == true`，与「文案合规」无关；即便只信打包期产物，旧包或手改 `copy.txt` 同样绕得过（与小红书 #631 同一个坑）。

**修复：** ① `src/copy_risk.rs` 新增共享 `json_block(&[Hit])`（`blocking: false` + hits + summary），`xhs_package` 改调它避免两边形状漂移；② `channels_package` / `channels_image_post` 在 `compliance.json` 写非阻断 `copy_risk`（图文包文案 + 短标题一起扫，不翻 `overall_passed`）；③ `channels_publish` 的 `ChannelsPublishPlan` 增 `copy_risk_high: Vec<ChannelsCopyRiskFinding>`，`plan_from_package` 收 `compliance.json.copy_risk.hits` 里 `high-risk` 记录并独立重扫 `copy.txt` / `title.txt`，按 `word@origin` 去重（旧记录未刷新时保守保留）；④ `run_channels_execute` 在 `cdp::run` 之前调 `execute_copy_risk_gate`，非空即拒，`notice` 只警示；⑤ `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / README 同步。

**防复发：** ① 同一张合规门禁表（AI 声明、copy_risk 硬拒）在「能自动点发表」的平台之间要横向补齐——小红书上线的闸门不能只留在小红书；② 打包端与发布端共用 `copy_risk::json_block` 一个序列化器，形状改一处两边同时变；③ 发布前判定继续从「将被发出去的 `copy.txt`/`title.txt`」重算并去重，不把打包期快照当唯一事实。

**证据：** 新增 `copy_risk::tests::json_block_is_non_blocking_and_lists_hits`、`channels_package::tests::copy_risk_block_warns_without_blocking`、`channels_image_post::tests::copy_risk_covers_copy_and_title_without_blocking`（真 PNG 走 `build_package`，断言 `overall_passed` 仍 true 且 hits 含文案与短标题两处）、`channels_publish::tests::plan_rescans_copy_and_title_and_dedupes_recorded_copy_risk`（缺 `copy_risk` 旧包重扫命中并报错、与记录去重只算 1、notice 不进名单、改干净正文未重打包保守保留、清掉旧记录后放行）。**边界：** 只扫 `copy.txt` / `title.txt`，图内与视频画面文字仍靠人工；未真机复测 `--execute` 拒绝路径；抖音 / 快手 / B 站等平台包仍未接发布侧硬拒；公众号 `preflight` 仍只警告不拦。

### 2026-12-24 发布侧只信 checks.json 的旧 copy_risk 记录：旧包缺段或打包后改正文就能绕过高危词闸门

**现象：** 上一条补的小红书发布侧高危词硬拒只读每篇 `checks.json.copy_risk.hits`。但 `checks.json` 是打包那一刻的快照：2026-12-13 之前打的旧包根本没有 `copy_risk` 段，打包后手改 `note.md` 改出新极限词也不会刷新它——预检收不到 high-risk，`--execute` 照样放行。

**根因：** 把「打包期生成的检查产物」当成了发布期的事实来源；真正会被发出去的是 `note.md`，不是 `checks.json`。另外 `xhs-package` 只在打包结尾写一次 `checks.json`，之后没有任何回写校验。

**修复：** ① `src/xhs.rs`：`copy_risk_high_findings` 增加 `note_md: &str` 参数，先收 `checks.json` 记录、再用 `crate::copy_risk::scan_markdown(note_md)` 独立重扫实际要发的正文；新增 `push_copy_risk_finding` 按 `word@origin` 去重（打包记录与重扫通常给同一条，重复计数会把 1 处报成 2 处）；`plan_package` 把读 `note.md` 提到收集命中之前。② `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / `XHS_PUBLISH_ZH.md`（§2 / §5 / §6） / README 同步「预检独立重扫 `note.md`」。

**防复发：** ① 发布前的合规判定要尽量从「将被发布的内容」重新推导，不要只信打包期产物——包是文件，能被手改、也会跨版本变旧；② 引入重扫时先设计去重键，否则打包记录 + 重扫会让命中数翻倍、截断「最多列 5 条」提前触发；③ 旧记录保守保留（正文改干净但 `checks.json` 仍留着命中时仍拒），宁可多拦一次。

**证据：** 新增 `xhs::tests::publish_rescans_note_md_and_dedupes_recorded_copy_risk`（缺 `copy_risk` 段的旧包从 `note.md` 重扫命中并可硬拒；同一条命中与 `checks.json` 去重后只算 1 处；旧记录未刷新时保守保留；重打包后放行）。**边界：** 只重扫 `note.md` 的标题/正文/标签，图内文字仍靠人工；未真机复测 `--execute` 路径；其它平台包同样没接。

### 2026-12-24 小红书广告法高危词只提示不拦：极限词上线即发，发布侧没有最后一道闸

**现象：** 用户反馈小红书账号已经违规；复核 `copy_risk` 链路：`xhs-package` 在 `checks.json` 写了 `copy_risk` 块（`blocking: false`），`plan_package` 根本不读它，`xhs-publish --execute` 对「行业第一」「最佳」这类 `high-risk` 命中照发，预检也一字不提。

**根因：** 2026-12-13 接入 `copy_risk` 时按「打包器只提示不制造噪音」的取舍把它排除在 `passed` 外；`plan_package` 只读 `compliance.json.overall_passed` / `publish_action` 与每篇 `checks.json.passed`，于是「打包端只提示」被默认推广成了「整条链只提示」。当时决策的放行前提（已有其它 fail 级硬门禁兜底、且使用者是手写作者）在自动发布 + 账号已违规的场景下不成立。

**修复：** ① `src/xhs.rs`：`CopyRiskFinding{note,word,origin}`、`XhsReport.copy_risk_high`（`serde default`）；`plan_package` 读每篇 `checks.json.copy_risk.hits`，按 `crate::copy_risk::Level::High.label()` 过滤出 `high-risk` 命中并推警告；`execute_refusal(&XhsReport)` 先判 `ai_generated` 再判 `copy_risk_high`；`run_xhs_publish` 在 `!execute` 早退之前用它返回 `XhsPublishError::Preflight`（不碰浏览器 / 台账 / `RISK_NOTICE`）。打包端 `checks.json.passed` / `overall_passed` 与 `plan_package().passed` 不变，`notice` 级（最好/最强/最大）只警告。② `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / `XHS_PUBLISH_ZH.md`（§2 / §5 / §6）/ README / `xhs_package.rs` 注释同步。

**防复发：** ① 「某检查只提示不拦」的取舍绑定在具体层（打包 / preflight），跨层复用要逐层确认——这次是打包与预检的取舍被默认推广到了发布侧；② 两级词表（High/Notice）要按消费场景选硬拒阈值（发布前对 High 硬拒、Notice 保留语境），不要一刀切；③ 判据复用 `Level::High.label()` 而非手写字面量，词表改了两边不会漂。

**证据：** 新增 `xhs::tests::high_risk_copy_blocks_execute_and_notice_only_warns`（high-risk 预检告警 + `--execute` 归 `Preflight` + notice 不拒），`xhs_package::tests::copy_risk_warns_without_blocking_the_package` 补 `copy_risk_high` 断言。**边界：** 未真机复测 `--execute` 拒绝路径；只扫标题与正文（按 `copy_risk::scan_markdown` 既有规则），不改写文案也不判语境，「行业第一」这类语界仍靠人；其它平台包未加发布侧高危险拒。

### 2026-12-24 小红书 AI 生成内容没有声明链路：合规包无 `ai_generated` 标记，发布侧也不拦自动发布

**现象：** 用户反馈小红书账号已经违规；按平台 2026-03 薯管家治理公告「禁止 AI 生成内容自动发布」复查本地链路：`xhs-package` / `package-all --ai` 对抖音、快手、B 站都写了 `ai_declaration_required` 与 README AI 声明清单，独独小红书包的 `XhsPackageOptions` 没有 `ai_generated` 字段——`package-all --ai` 也传不进去，`compliance.json` / `checks.json` 都没有 AI 标记，`xhs-publish --execute` 对 AI 内容照发不误，预检也不提一个字。

**根因：** `xhs_package` 是从照片归档演化出来的早期包，AI 声明字段只在后来的三平台包里补过，没有回头补到小红书包；发布侧 `plan_package` 只读 `overall_passed` / `publish_action` / 源指纹，不知道 AI 标记；`XhsPackageOptions` 是结构体字面量构造（无 `Default`），加字段后 12 处测试构造点会直接编译报错，这也是漏改未被发现的原因。

**修复：** ① `src/xhs_package.rs`：`XhsPackageOptions.ai_generated`；图文与视频两条构造分支都写 `compliance.json.ai_generated`、每篇 `checks.json.ai_declaration_required`，README 加「内容含 AI 生成成分（`--ai`）… 请人工 App 内发布并勾选平台 AI 声明」与第 4 条人工清单。② `src/xhs.rs`：`XhsReport.ai_generated`（`serde(default)`）；`plan_package` 读 `compliance.json.ai_generated` 并在为真时向 `warnings` push 警告；`run_xhs_publish` 在 `!report.passed` 之后、`!execute` 早退之前，对 `execute && ai_generated` 返回 `XhsPublishError::Preflight`（不开浏览器）；预检仍可跑。③ `src/cli.rs`：`XhsPackage.ai_generated`、`--ai` flag、usage 与 golden 表更新；`src/app_content_commands.rs` / `src/package_all.rs` 透传（`package-all --ai` 终于传到 xhs）。④ `help.rs` / `COMMANDS*.md` / `PLATFORM_RULES_ZH.md` / `XHS_PUBLISH_ZH.md`（§2 未验证表 + §5 + §6） / README 同步。

**防复发：** ① 平台治理公告写死「禁止 AI 生成内容自动发布」的，打包端要有标记字段、发布端要在碰浏览器之前硬拒，两者缺一不可——只有 README 提醒等于没有门禁。② 给多平台 `SharedInputs` 加字段时，逐个平台检查是否透传，别只看 `assert_eq!(manifest["inputs"][...])`——manifest 对了不代表子包吃到了。③ 内容是否 AI 生成只能由人用 `--ai` 声明；不加而绕过是掩耳盗铃，不能当合规结论。

**证据：** 新增单测：`xhs_package::tests::ai_generated_flag_is_recorded_in_compliance_checks_and_readme`、`ai_generated_video_package_also_records_declaration`、`xhs::tests::ai_generated_package_warns_in_preflight_and_refuses_execute`、`non_ai_package_has_no_ai_warning`，`package_all` 测试补 xhs `ai_generated` / `ai_declaration_required` 断言；`cli` golden 加 `--ai`。**边界：** 未真机验证小红书 App 内 AI 声明入口与流程；不能回滚已下发的违规；非 AI 内容自动发布是否合规仍属平台治理公告的灰区（§6 已写明）。

### 2026-12-23 iCloud vault 的 dataless 占位符让 `status` / `health` 阻塞：遍历 时不碰 `SF_DATALESS` 并报告 `skipped_dataless`

**现象：** 用户的 Obsidian vault 放在 iCloud Drive，43200 个文件里约 36318 个是 dataless 占位符（本地只有元数据，内容还在云端），`moonpub status` 跑满 60 秒超时；`check` 还会把占位 `.media_id` 当成已推送或触发按需下载，`health` 递归扫 vault 同样卡住。

**根因：** 读目录后直接对每个条目做 `path.exists()` / `fs::read_to_string()` / `has_frontmatter()`，macOS 遇到 dataless 占位符会触发云端按需下载（或长时间挂起）。占位符不能只靠扩展名识别，必须读 `st_flags()` 的 `SF_DATALESS`（`0x4000_0000`）。

**修复：** 复用 `src/system.rs` 的 `is_dataless_placeholder`（`symlink_metadata` + `st_flags`，非 macOS 恒 `false`）与 `read_dir_skipping(dir, skip) -> (路径, 跳过数)`：`src/status.rs` 的 `list_markdown_files_skipping` 跳过并计数 dataless `.md`，`read_statuses_skipping` 把 dataless 状态日志当空，`StatusStageReport.skipped_dataless` 汇总到 `status --json` / `workspace --json` 顶层与每个 stage，文本在阶段行后打印 `⚠ skipped N iCloud dataless files (not downloaded)`；`src/health.rs` 的 `walk` 跳过并计数 dataless 文件与目录，`waiting.media_id` 改走 `bundle::read_media_id_file`（不触发下载），`HealthReport.skipped_dataless` 进 JSON 并在文本首行给出警告；`src/bundle.rs::read_media_id_file` 入口判 dataless 返回 `Ok(None)`。所有公开入口默认用真实探测，内部函数接受 `is_dataless: impl Fn(&Path) -> bool` 供单测注入闭包模拟（临时目录造不出真实 dataless 文件）。`schema_version` 不变，JSON 字段恒存在，为 0 时文本不打印该行。

**防复发：** ① 任何遍历用户 vault 的路径（`read_dir` / 递归 `walk` / 读文件）必须先过 dataless 判据，不能先 `exists()` 或直接 `read_to_string`；② 新增遍历消费者时从 `system::read_dir_skipping` 取路径与跳过数，不要各自写 `fs::read_dir`；③ 计数口径要明确（status 只计 `.md`、health 文件与目录都计）并在文本与 JSON 同时暴露；④ 「跳过」必须带警告与计数，不能静默丢文件；⑤ 测试用闭包注入，不依赖真实 iCloud 环境。

**证据：** `cargo nextest run --all-features` 3276 passed / 2 skipped（独立 `CARGO_TARGET_DIR`）；新增单测：`status.rs` 4 条（dataless markdown 跳过计数、dataless 阶段目录、dataless 状态日志、文本警告行）、`health.rs` 2 条（walk 跳过文件与目录并计数、文本警告）、`bundle.rs` 1 条（dataless media_id 按未推送）、`protocol/workspace.rs` 1 条（`skipped_dataless` 在 status/workspace JSON 与文本的 >0 / 0 行为）；`tests/status_contract.rs` 新增 1 条（真实二进制 `status --json` / `workspace --json` 顶层与每 stage 的 `skipped_dataless` 为 0，文本不多行）。**边界：** 测试用闭包模拟 dataless（临时目录无法构造 `SF_DATALESS` 文件），未在真实 iCloud vault 上重跑 36318 文件场景；未跑变异测试；`read_dir_skipping` 读目录失败时软失败返回空（不再返回 `AppError::Io`）。

### 2026-12-23 五平台合规包 `FORBIDDEN` 只认 `http(s)://` / `www.`：裸域名文案带着 `overall_passed=true` 发出去，被平台按站外导流提示违规

**现象：** 2026-12-22 发布的小红书笔记（iPhone 单张照片视频化 v1/v2 与 Ferry 项目图文）发布截图显示「发布成功」，随后收到平台违规提示；本地 `compliance.json` / `checks.json` 却全是 `overall_passed: true`、`forbidden_hits: []`。对应文案里带着配乐署名 `incompetech.com`、项目仓库 `github.com/qiaopengjun5162/ferry`，都没有协议头也没有 `www.`。本地 `.moonpub/` 与 `writing/` 没有任何平台违规记录，平台具体判定哪一篇只能到创作者后台通知/违规中心核对。

**根因：** `src/xhs_package.rs` / `channels_package.rs` / `kuaishou_package.rs` / `douyin_package.rs` / `bili_package.rs` 的 `FORBIDDEN` 只匹配 `http://`、`https://`、`www.` 这三种外壳；`incompetech.com` 与 `github.com/...` 属于裸域名，扫描直接放行。平台审核对「站外导流」认的是域名而不是协议头，本地门禁与平台口径之间就留了一条缝。

**修复：** 新增 `src/bare_domains.rs`，扫描连续 ASCII 域名 token 并要求「至少两段标签、每段非空且 ≤63 字符、不以 `-` 开头/结尾、末段是纯字母且在 `COMMON_TLDS` 里」，命中输出 `站外域名（<domain>）`；五个合规包的 `forbidden_hits` 统一追加 `bare_domain_hits(text)`（与带协议头 URL 同档，不接受 `--allow-terms` 豁免）。kuaishou / douyin / bili 的 `forbidden_hits` 返回类型从 `Vec<&'static str>` 改为 `Vec<String>` 以携带域名。文件名与版本号不误报（`note.md`、`01.mp4`、`Node.js`、`v1.0`、`3.14`、`e.g.`、坐标数值对）。每个包各加一条裸域名命中 + 不误报单测，`bare_domains.rs` 自带 6 条单测。

**防复发：** ① 合规包禁词表里凡涉及「站外链接」，必须同时覆盖带协议头与裸域名两种写法，且由同一个共享判据提供，别各包抄一份正则再漂。② 裸域名判据只认常见顶级域而非「任意 `word.word`」，避免把文件名 / 版本号 / 技术名词误报成违规。③ 平台给出违规提示时，先拿本地 `compliance.json` 与文案逐项对账，别把 `overall_passed=true` 当成平台审核结论。

**证据：** `cargo nextest run --all-features --lib bare_domains` 11 passed；`cargo nextest run --all-features` 3184 passed / 2 skipped、严格 clippy 0 warning、`./scripts/check-clean.sh` 3383 个生产函数 / 28 笔债、`./scripts/lint-docs.sh --changed` 0 issues（同一 worktree）。**边界：** 裸域名判据是常见顶级域词表 + 形状校验，不查 DNS、不覆盖需要 `--allow-terms` 语境判断的短词；也不能回滚平台已经下发的违规判定，已发笔记需到创作者后台改文案或申诉。

### 2026-12-22 Windows 发布资产 `.sha256` 用 `Out-File` 写出大写 hex + CRLF：`shasum -a 256 -c` 把 `\r` 算进文件名

**现象：** 核对已发布 release 资产时，Windows 的 `moonpub-windows-amd64.zip.sha256` 用 `shasum -a 256 -c` 自检直接失败，报错形如 `: No such file or directory64.zip`（见 `docs/RELEASE_CHECKLIST.md` 第 4 步 2026-12-17 对 v0.4.56 的实测记录）。Unix 的 `.tar.gz.sha256` 同一命令正常。

**根因：** `release.yml` 的 `Package (Windows)` 用 `"$hash  moonpub-...zip" | Out-File -Encoding ASCII` 写校验和：`Get-FileHash` 的 `Hash` 默认大写，`Out-File` 在 Windows 上结尾换行是 CRLF。`shasum -c` 不剥行尾 `\r`，把它算进文件名的一部分，于是拿着 `moonpub-windows-amd64.zip\r` 去找文件。`release-smoke` 自己的解析器兼容大小写与空白所以一直绿，掩盖了用户在 Windows/跨平台自检时的失败。

**修复：** `.github/workflows/release.yml` 的 `Package (Windows)` 改为 `(Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()`，拼成 `"$hash  $file"` 加 LF 换行（单行 LF），用 `[System.IO.File]::WriteAllText` 写盘，写完回读断言等于预期且不含回车符（CR），否则 `throw`；形状与 Unix `sha256sum`（小写 hex + 两空格 + 文件名 + LF）完全一致。`docs/RELEASE_CHECKLIST.md` 第 4 步同步写明旧资产（≤ v0.4.66）与新资产的差异及手工比对旧资产的取字段方式。`tests/release_smoke_contract.rs` 新增 `windows_checksum_is_written_canonical_lowercase_lf`，剥掉注释行后断言 release.yml 不再含 `Out-File -Encoding ASCII`、且含 `ToLowerInvariant()` 与 `[System.IO.File]::WriteAllText`。

**防复发：** ① 跨平台产出的校验和统一小写 hex + 两空格 + 文件名 + 单行 LF（`sha256sum` 形状），不要用 PowerShell `Out-File` 的默认编码/换行；写盘后立即回读断言形状，坏形状在打包步骤就红，不要等到用户自检。② 写「workflow 文本里不许出现某字符串」的契约测试要先剥 `#` 注释行，否则解释历史坑的注释本身会把测试打红（本轮第一版就撞上）。③ 对账器兼容宽松形状是好事，但不能拿「对账器绿」当「用户能 `shasum -c`」的证据。

**证据：** `cargo nextest run --all-features --test release_smoke_contract` 9 passed（含新增那条）；`./scripts/check-actions.sh --selftest` 与 `./scripts/lint-docs.sh --changed`、`cargo fmt --all -- --check`、`git diff --check` 通过。**边界：** 修好的形状在下一次 tag 发版跑 `release.yml` 时才会产出真实 Windows 资产；本轮只以 workflow 文本契约 + 打包步骤内写后自检锁住形状，没有在真实 Windows runner 上重跑 `Package (Windows)`，也没有重新下载旧资产实测。

### 2026-12-21 单测把 `wxid_demo` 写进工作区 `.moonpub/preview_to`：每次手机预览都 `ret=64503 发送预览消息失败`

**现象：** `moonpub push` / `moonpub test-yulan --appmsgid 100020714` 走 cookie 预览发送时，微信后台返回 `ret=64503` / `err_msg=发送预览消息失败`，终端只打一行 `⚠ 预览返回 ret=64503`，文章草稿建好了但手机微信永远收不到预览（此前多轮 push 日志里都是 `yulan` 软失败）。

**根因：** 工作区 `.moonpub/preview_to` 里存的是 `wxid_demo`（9 字节、mtime 2026-12-20 15:11），不是任何真实微信号。`src/publish_steps.rs` 的 `persist_preview_to` 按 CWD 写 `.moonpub/preview_to`，而 `cargo nextest` 跑单测时 CWD 就是仓库根目录；`yulan_retries_fetch_when_page_refresh_aborts_it` 用 `Some("wxid_demo")` 模拟 `ret=0` 成功，于是每跑一次单测就把占位接收人写进工作区配置。之后 `step_yulan` 的优先级 `--to > WECHAT_PREVIEW_TO > .moonpub/preview_to > 页面自动探测` 命中这个假微信号，微信自然每次都返回 64503。`autodetect_preview_wxname` 在页面 localStorage 也找不到候选，所以真实接收人只能由用户提供。

**修复：** `preview_to` 的读写路径统一成 articles 根下的 `<articles>/.moonpub/preview_to`（与发布台账 `publish-ledger.json`、反馈 `feedback.jsonl` 同一个 `.moonpub` 约定），由命令入口把 `options.articles` / `articles_dir` 显式传进 `auto_configure` → `run_configure_plan` → `step_yulan` 与 `test_yulan_for_title` / `test_yulan_for_appmsgid`，`step_yulan` 不再从 CWD 猜路径，也不用 `#[cfg(test)]` 把生产分支藏掉；`step-test` 的账号名片搜索名也改走 `run_step_test_command(&options.articles, …)` 并复用 `publish_steps::preview_to_from_config`，全仓不再有从 CWD 读 `.moonpub/preview_to` 的读点。单测传每个用例独立的临时目录：`yulan_retries_fetch_when_page_refresh_aborts_it` 断言成功一次后接收人真的落在临时 `.moonpub/preview_to`，`preview_to_round_trips_under_the_articles_root` 覆盖读写往返与空占位文件判 `None`。help / `docs/COMMANDS*.md` 同步写明 `<articles>/.moonpub/preview_to`。手工把工作区里的占位文件改名为 `.moonpub/preview_to.fake-wxid-demo`（真实微信号需用户提供后重新 `--to` 发送并自动持久化）。

**防复发：** ① 会落盘用户配置/状态的函数，路径必须由调用方（articles 根）显式传入，不要在函数内部读 CWD；单测传临时目录，既证明真实落盘又不会污染工作区。② 预览发送失败必须报告接收人与 `ret`，不要只说「失败」：`ret=64503` 时优先检查 `<articles>/.moonpub/preview_to` 是否是占位符或过期微信号。③ 用户说「预览」默认指手机预览发送，本地 HTML 预览不能替代。

**证据：** 修复前 `./target/debug/moonpub test-yulan --appmsgid 100020714` 输出 `preview resp: {"status":200,"body":"{\"ret\":\"64503\",\"err_msg\":\"发送预览消息失败\"..."}`；移走 `.moonpub/preview_to` 后同一命令不再拿假微信号发送（走 `yulan-no-recipient` 提示）；`cargo nextest run --all-features publish_steps` 48 passed，跑完 `.moonpub/preview_to` 不存在；`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 干净，`cargo fmt --all -- --check` 通过。

### 2026-12-18 小红书 RedSkill 批量实发：登录恢复只等不重放、场景标签晚渲染、非常规扩展名被平台过滤

**现象：** 2026-12-18 用 `moonpub xhs-skill-upload ... --execute --json` 连续发布本地 Rust skill。`--headed` 扫码后两条均成功（`submitted: true` / `outcome: "发布成功"`）；但随后 headless 重试先后在 25s、60s、90s 均报「小红书登录态在 Ns 内没有落到已登录页」，改用 `--headed` 回落后立刻通过；一次恢复成功后又在已填好的表单上报「找不到场景标签『编程开发』（页面标签可能改版）」。`rust-worktree-merge` 首次提交则被平台拒绝并 toast「已过滤不支持的文件格式」——zip 里带 `scripts/merge-gates.sh.template`。另外浏览器阶段失败走 `automation_failed`，`error/v1` 的 `first_check` / `next_step` 把人送去 `moonpub wechat-health`，与 RedSkill 上传无关。

**根因：** ① `restore_session` 注入 cookie 后只调用 `wait_logged_in` 纯轮询 URL，首次 `goto_creator` 冷启动有概率停在空白页或先被弹到 `/login`，不重放导航就只能白等到超时；默认预算 `DEFAULT_RESTORE_WAIT_SECS=25` 也低于文件内早已记录的 53.6 秒 SPA 稳定实测。② `.skill-form__tag` 选项与表单字段渲染不同步，旧 `ensure_tags` 一次探针未命中即失败，且不报告页面实际渲染了哪些标签。③ 平台的 zip 文件过滤规则不认 `.template` 这类非常规扩展名，只返回一句通用 toast，本地没有任何提示。④ 错误分类复用 `AutomationFailed` 借用了微信通道的诊断形状。

**修复：** ① `src/xhs.rs`：默认恢复等待提到 60s 并用 `const _: () = assert!(DEFAULT_RESTORE_WAIT_SECS > 53)` 锁死；新增 `restore_nav_needs_retry` 与 `wait_restored_login`，页面停在空白 / `about:` / `chrome://` / 非创作者域 / `/login` 满 1.5s 后重放一次 `goto_creator`，之后仍需连续两次命中已登录 URL 才返回。② `src/xhs_skill.rs`：新增 `TAG_READY_WAIT_MS = 8_000`，`ensure_tags` 在预算内轮询标签出现，`tag_probe_js` 返回 `rendered` 列表，超时错误写出等待秒数与已渲染标签；`classify_publish_state` 对含「文件格式」的失败 toast 追加提示「检查 skill 包内是否有平台不支持的扩展名，如 .template；改为常见扩展名后重试」。③ `src/error.rs` / `src/app_syndicate.rs` / `src/protocol/error.rs`：新增 `AppError::XhsSkillUploadFailed` 与 `ErrorCode::XhsSkillUploadFailed`（`error/v1` code `xhs_skill_upload_failed`，`ALL` 38→39），`next_step` 改为 `moonpub xhs-skill-upload <skill-dir> --execute --headed`，不再指向 `wechat-health`。

**防复发：** ① 登录恢复不能只等不重放：SPA 冷启动首次导航是瞬时态，重放一次比盲等满预算有效，预算默认值要与实测秒数绑定而不是凭感觉填。② 「找不到某元素」的错误必须带上实际存在的同类元素，晚渲染的控件用轮询等而不是一次探针定生死；③ 平台静默过滤类失败（文件格式、不支持扩展名）要把常见坑写进错误提示，打包前尽量用常见扩展名；④ 浏览器自动化失败不能默认归到微信通道的 `AutomationFailed`，不同平台的错误诊断要分开。

**证据：** 两条真实提交 JSON（`/tmp/exec-rust-ci.json`、`/tmp/exec-rust-merge.json`）：`rust-nextjs-wasm-ci-uplift`（名称「Rust WASM CI加固」14 单位、详细介绍 3947 单位、zip sha256 `84eab56479546d74c00de25800d4c0acff4bc7ea84530f7a3922e29eb11a74ab`）与 `rust-worktree-merge`（名称「Rust 冲突收口」9 单位、详细介绍 5228 单位、zip sha256 `f857e3a675581e825582dfc04ece0f1973f50db8a25e56ca425935d990d73876`）均 `submitted: true` / `outcome: "发布成功"`，`tags: ["编程开发"]`。失败样本：`rust-worktree-merge` 改名前平台 toast「已过滤不支持的文件格式」；headless 多次报「登录态在 25s/60s/90s 内没有落到已登录页」；恢复后报「找不到场景标签『编程开发』」。单测新增 `restore_nav_needs_retry_detects_transient_navigation_states`、扩充 `free_point_helper_and_probes_reject_obstructed_clicks` 与 `publish_state_classification_and_timeout_diagnostics_cover_all_branches`。**边界：** 平台 toast「发布成功」只代表提交成功，不代表审核通过或已上架；上述代码修复本身尚未在改后重新跑真机 RedSkill 提交，仍以单测与全量门禁验证为准。

### 抖音图文真机发布五连坑：正文段间字面 `*`、相对路径挂死、热点焦点写进标题、封面页卸载表单、发布前没有自检

**现象：** 2026-12-17 用竖版橄榄橙卡真发《读不下去的书，就别读了》抖音图文时，填表链路出现五类只在真机暴露的静默失败：① 正文一次性 `InsertText` 含 `\n\n`，编辑器框里看似正常，手机预览每段前多出字面 `*`；② 素材用相对路径传给 `DOM.setFileInputFiles` 直接挂死；③ 关联热点框点击后未真正获得焦点，后续 `InsertText` 把查询词写进仍持焦点的标题框（标题被写成 Web3 再被清空），清空逻辑也只按 activeElement 盲清；④ 填完后 `set_cover` 点「编辑封面」跳到独立 `content/publish/poster` 页并卸载填好的表单，合集下拉选择后弹层还开着；⑤ 点「发布」前只看按钮文案，标题被改坏、正文缺失或 URL 跑偏都可能照样点下去。另外页面 target 无响应时 `save_screenshot` 会把主流程无限挂住。

**根因：** 把「调用了 CDP 方法」「点了按钮」当成「状态已生效」。内容编辑器只信 trusted 回车键事件，`insertText` 里的换行不是段落边界；文件 input 的相对路径在浏览器进程上下文解析；`focus()` 执行完不等于焦点落到目标元素；「编辑封面」是路由跳转不是弹窗。发布前也没把页面上的真实内容与计划对账。

**修复：** ① `plan_from_package` 对素材 `canonicalize` 成绝对路径。② 正文改 `fill_body_paragraphs`：`body_paragraphs` 按行拆段、丢空行，每段 `Input.insertText`，段间用 `press_enter` 发 rawKeyDown → char(`\r`) → keyUp 三阶段真实回车（`enter_key_event` 纯函数带单测）。③ `focus_hot_topic_input` 返回 `document.activeElement === inp`；`set_hot_topic` 发 `InsertText` 前二次校验 activeElement 是 placeholder 含「热点」的 INPUT，失败打印并跳过；清空也只作用于热点框。④ 删除 `set_cover`，封面保留默认第一张图（01 封面卡），合集选完点「基础信息」收起弹层。⑤ `publish_and_verify` 点发布前硬校验：URL 含 `content/post/image`、可见标题等于计划标题、每段正文前 12 字出现在 `body_text`（编辑器段尾带零宽空格 `\u200b`，不能跨段比对），任一不符直接报错拒点。⑥ `cdp::shot` 与 CDP 调用加 15s 超时，切图文 tab 后 `wait_image_input_ready` 轮询取代固定 sleep。

**防复发：** ① 编辑器段落边界只能靠 trusted 回车键事件，别用 `insertText` 夹换行；② 交给浏览器的文件路径一律绝对路径；③ 输入前校验 `document.activeElement`，清空也只清目标元素；④ 会导航的控件（编辑封面）会卸载表单，填表完成后不再进入；⑤ 发布前用可见标题 + 每段正文前缀 + URL 对账，回执仍永不输出 `Published`；⑥ 凡 CDP 调用与截图都要有超时。

**证据：** 真机真发：`moonpub douyin-publish target/douyin-ascii --execute --confirm-publish --article writing/articles/09-读不下去的书就别读了.md` exit=0，mode=`published-pending-review`；9 张图上传、5 个话题成标签、自主声明「内容为个人观点或见解」、音乐「时光静好（钢琴曲）」；`target/douyin-ascii/publish-log/03_after_publish_click.png` 显示绿色 toast「发布成功 分享给朋友」且 URL 变为 `content/manage?enter_from=publish`；`02_after_body.png` 手机预览段间无字面 `*`；`05_verify_content.png` 内容管理页当时「加载失败」判 `unverified`，统一台账 douyin 记 `package_ready`（未虚报 `Published`）。单测：`douyin_publish::tests::body_paragraphs_drops_blank_lines_between_paragraphs`、`enter_key_event_payloads_deserialize_for_all_three_phases`。

**边界：** 热点库当时无匹配未真关联；合集账号无可选项；内容管理页加载失败，作品公开状态仍需在创作者中心人工确认。

### 修好的补丁留在 `/tmp` 隔离 worktree：跑过测试却没有进 main，等于没修

**现象：** 2026-12-17 用 `git worktree list` 逐个核对全部 worktree 后发现，多处隔离 worktree 里躺着已修好但从未合入 main 的改动：`/tmp/moonpub-yulanfix`（`test-yulan --appmsgid` 预览 + xhs SPA/原创弹窗修复，2 笔未合入提交 + 未提交 `src/xhs.rs`）、`target/wt-docs-position`（ai_flavor 重构提交 + 未提交 newspic 广告 JS 白名单）、`target/wt-relfix`（v0.4.54 发版判据文档）。主工作区还停在旧分支，这些修复对 `origin/main` 完全不可见，等于没修。

**根因：** 「隔离 worktree」只解决了「不碰主工作区 WIP」，没有定义「谁负责把改动送回 main」；验收口径停在「本地测试绿」，没把 push → PR → CI → squash 合并当成修复的一部分。多个 worktree 并行后状态散落，只能靠人记。

**修复：** 从 `origin/main`（`83dbe76`）起 `target/wt-rescue`（分支 `fix/rescue-stranded-work`）：已提交的逐笔 cherry-pick，未提交的用 `git apply --3way` 应用；冲突按两边并集手工合并（#474 的 `collection`/`output` 与 `appmsgid` 共存，同步 GOLDEN / help / `docs/COMMANDS*.md`）；`clean.toml` 账本按实测 `--bless` 并把新超限的 `Command::TestYulan` arm、`confirm_original_modal` 嵌套、`publish_one` 分别拆成 `run_test_yulan_command`、扁平分支、`wait_publish_page_ready`/`dismiss_original_overlay`，账本收在 31 笔（`app.rs::run` 1027→985、`cdp.rs::setup_editor_for_draft_impl` 133→127）。跑完全量门禁后 push 开 PR squash 合入。

**防复发：** ① 收尾时用 `git worktree list` + 逐 worktree `git status --short` 与 `git log origin/main..HEAD --oneline` 清点，修好的改动唯一终点是 `origin/main`；② 隔离 worktree 创建时就约定合并出口，「跑过测试」不是完成；③ 改完尽早提交，未提交 diff 在 `/tmp` 会被系统清理。

**证据：** 全量门禁在救援树实测：`cargo fmt --all -- --check`、严格 clippy、`cargo nextest run --all-features` **2619 passed / 2 skipped**、`./scripts/check-clean.sh` **2332 个生产函数 / 31 笔债**、`./scripts/check-invariants.sh` 76 条（auto 75 / manual 1）、`./scripts/check-gates.sh` 11 道一致、`./scripts/lint-docs.sh --changed` 0 issues、`typos` 与 `taplo fmt --check` 通过。

**边界：** 本轮只把既有修复合回 main 并用单测/全量门禁证明未破坏行为，未重新在真机跑小红书发布与公众号预览发送，也未跑 scoped 变异测试；`/tmp` 下与 `target/wt-relsmoke`（活跃 PR #475）及主工作区共享 WIP 未动。

### 小红书原创声明权益模态挡住发布按钮：点开开关 ≠ 声明成功，勾选须知与「声明原创」都要点

**现象：** 2026-12-17 发布《读不下去的书，就别读了》小红书笔记：登录恢复 ✅、切「上传图文」✅、9 张图上传 ✅ 后停在最后一步，日志为 `发布按钮被「笔记完成原创声明后，将获得以下权益1. 获得原创笔记标记2. 平台保护你的作品，」遮挡，未点击` → `unconfirmed`（未发布），连续多轮如此；`原创声明：已开启（switch @ 485,332）` 却仍是挡住状态。另穿插出现 `打开发布页` 跳 `/login`、`图文 tab 未找到`、`发布页没有出现上传控件`。

**根因：** 三处事实与假设不符。① 打开「原创声明」开关后并非直接生效，而是弹出 `.d-modal-mask .d-modal` 权益模态：`已阅读并同意《原创声明须知》` 复选框 + `声明原创` 按钮（未勾选时 `disabled`），未确认前模态一直盖住发布按钮；旧 `toggle_original_declaration` 点完开关就读 switch class 判成功，根本没处理模态。② 首版模态探测把已勾判断成 `/checked/.test(className)`，而 `unchecked` 也含 `checked` 子串 → 判据恒真，从不点复选框，空转 14 轮超时。③ SPA 容错导航不等 load；session 恢复后点击发布页可能先落 `/login` 再切回，`select_image_tab` 的 20 轮×0.5s（约 10s）等不到上传控件就放弃。

**修复：** `original_modal_js()` 探测模态（`agreed` 必须排除 `unchecked`）与按钮 `disabled` 状态；`confirm_original_modal()` 用 DOM `click()` 触发 `.d-checkbox` 的 React onChange，等 `声明原创` 按钮可用后 CDP 坐标点击并等待模态关闭；`toggle_original_declaration` 点开关后调用它；`publish_one` 在 `goto_publish` 后 `wait_css("input[type=file]", 25s)`（失败重发一次再等 20s）才切 tab；`click_publish_button` 对文案含「原创/权益」的遮挡追加一次移鼠标 + Esc 重探。

**防复发：** ① 开关类设置「点完算成功」要以服务端/界面最终态为准，弹窗是流程的一部分，不是噪声；② 字符串匹配状态类名必须处理反义前缀（`unchecked`/`disabled`/`inactive`），本仓库同型坑第二次（第一次是开关模糊匹配命中文案容器）；③ SPA 路由跳转后的就绪判定要等目标控件出现，不要用固定 sleep/短轮询赌；④ 排查真机 DOM 用 `MOONPUB_XHS_DUMP_DOM=<path>` 落盘，比反复猜选择器快得多。

**证据：** `original_modal_js_targets_checkbox_and_declare_button` 钉住排除 unchecked/按钮 enabled 判据；修复后真发成功：`✅ 勾选《原创声明须知》：js-click` → `已确认原创声明须知并提交声明` → `已发布 note-01：https://creator.xiaohongshu.com/publish/success?...`，截图 `writing/articles/09-读不下去的书就别读了-pkg-v056/xhs/publish-log/note-01.png` 显示「发布成功」；`~/.config/moonpub/xhs-publish-ledger.json` 新增该条（title 读不下去的书，就别读了，at=1797447909）。诚实边界：真实发布只跑通这一篇（9 图卡片），未跑全量门禁与变异测试。

**可迁移的部分：** 「已实现的流程每次又像重写」多半不是逻辑不固定，而是修好的改动没进主干（留在 `/tmp` worktree 被清理）或输入一变（改文章→源指纹变）旧包/旧状态失效；修完立刻提交合并，固定成一条命令链（cards → xhs-package → xhs-publish），比下次重新踩一遍便宜得多。

### 审计者自己的调用点没人对账：「无限递归」不是无解，是把判据交给下一个执行者

**现象：** 2026-12-16 那轮给 `gates.toml` 补上「调用点对账」之后，它自己的边界 ② 写着一句实话：`check-gates.sh` 故意不进这张表（挂进去就得给它登记「怎么证明会红」，无限递归），所以**把 `./scripts/check-gates.sh --selftest` 从 CI 删掉，全部门禁照绿，只有人工评审会发现**。同理，只留自测那行、把不带标志的量仓库那行删掉，也没人发现 —— 而「只剩自测、真实对账不跑」正是上一轮刚修的形状。本轮核查：仓库里没有任何测试读过真实的 `.github/workflows/`。

**根因：** 自引用系统的常规陷阱 —— 让审计者审计自己，要么循环引用，要么靠同一个可能有缺陷的判据自证。把证明封闭在一个执行者里，这个洞就只能靠人守。

**修复：** 不拿判据、拿**执行者**。`tests/gates_selftest_contract.rs` 新增三条：`the_auditor_itself_is_wired_in_ci`（非注释行同时出现 `scripts/check-gates.sh` 与 `selftest` token）、`the_auditor_also_runs_the_real_reconciliation_in_ci`（另有一行调用它但不带 selftest token，即量仓库那条真的在跑）、`the_call_site_rule_is_not_vacuously_true`（判据自身不是恒真）。`gates.toml` 的 legend 与 `AGENTS.md` 的对应段落把「已知残留」换成这条对账，并登记 `invariants.toml` id=76（gate = `test`）。

**防复发：** ① 「登记表 + 校验器」结构里的递归问题，出路是把同一条判据再交给**下一个执行者**（nextest / 另一个二进制 / CI 里的另一个 job），不是让审计者审自己。② 副本不是冗余，是本题的解：新判据故意**不 import** `src/bin/check-gates.rs::mentions_selftest` —— 被审计者出具自己的清白证明，会把两个洞绑成一个，那个函数退化时「别人有没有被跑」与「审计者有没有被跑」会一起静默变绿；代价是两处形状得同步，所以两份代码互相指了对方的名字。③ 判据副本必须自带一条反验伪的单测（注释行不算 / 不带标志不算 / token 在别的脚本行上不算 / 两种写法算），否则「真仓库那条断言」只是把危险延后。

**证据：** 7 条注入逐条证明会红（harness 是单文件 Rust `target/inject-auditor.rs`，跑完按字节还原 `.github/workflows/build.yml` 与测试文件并复核 `restored_identical=true`、`missed_anchors_or_uncaught=0`）：删 `--selftest` 行 → `the_auditor_itself_is_wired_in_ci`；删不带标志那行 → `the_auditor_also_runs_the_real_reconciliation_in_ci`；整行改成注释 → 同第一条；`calls_selftest` 恒真 / `calls_without_selftest` 恒真 / 去掉注释过滤 → 均 `the_call_site_rule_is_not_vacuously_true`；`calls_selftest` 恒假 → 同时红两条。全部 rc=100 且 `compile_error=false`。同树门禁见 `PROGRESS.md` 同日条目与 `writing/operations/2026-12-17-*.md`。PR #469 squash 落地 main 为 `c381f55`；落地前 `test` job（check-run `153613596897`）的 `Test` 步骤是 `2599 tests run: 2599 passed, 2 skipped`，三条新断言在该次 run 的第 2456–2458 个测试位置均 PASS —— 「审计者的接线在远端真的被校」从此不再只是本地事实。本轮没跑 scoped 变异测试：改动全在 `tests/` 与文档，`cargo mutants` 默认不碰测试代码，所以这三条断言的可证伪性**只由上面那 7 条注入承载**，不要当成变异测试结论。

**边界：** ① 这三条只证明 CI 文本里有那两行，不证明那两次调用真的执行过（执行证据是 CI 日志与 `the_real_repository_passes_its_own_gate`）。② 它守的是 `build.yml` 现状；若将来把 `check-gates.sh` 挪进 `just check` 链，`gates.toml` 侧必须同步登记，否则两处判据分叉。③ `mentions_selftest` 的 token 化匹配留有一个已知宽容面：脚本名本身含 `selftest`（如 `check-selftest.sh`）时，不带标志的调用也会被算成调用点；仓库目前没有这种名字的 gate，新名字时先想到这条。

**文章角度：** 「谁来监督监督者」的工程答案不是套娃，而是换一层：把同一条判据交给另一个独立执行者，并故意不用同一份代码。

### 迭代期公众号预览失败：按标题点进了同名草稿堆里的错误那篇，不是 token 问题

**现象：** 反复迭代同一篇文章（多次 `push`）后，`test-yulan --title <标题>` 发预览稳定失败：`Failed to fetch` / `无法从编辑器页获取 token/appmsgid`。日志里 `click <标题> btn[5] of 10` 是关键——草稿列表里有多个同名草稿，按标题点中的是第 6 个按钮对应的那篇，不是刚 push 的 `.media_id` 那篇。

**根因：** `setup_editor_for_title` 走「草稿列表 → 标题文本匹配 → window.open 进编辑器」，标题不唯一时选错草稿；选中的草稿 appmsgid 与预览 fetch 用的不是同一篇，接口返回失败。我最初误判成「session 恢复后 URL 没 token」，补了 token 恢复（导航首页重取）和 fetch 重试，两者都对但都不是主因——真因是草稿歧义。

**修复：** 给 `test-yulan` 加 `--appmsgid <id>`，走 `setup_editor_for_draft(appmsgid)` 直接构造带 token 的编辑器 URL（能力本就在 `cdp.rs`，CLI 没接出来）。迭代期用 `.media_id` 里的数字直连，`--appmsgid 100020536` 一次成功（`ret=0`）。另保留两处防御：token 为空时导航 `mp.weixin.qq.com` 重取；同源 fetch 被页面刷新 abort 时在 Rust 侧等 2s 重试（sleep 必须放 Rust 侧，放 JS 会撑爆 CDP evaluate 返回空）。

**防复发：** 预览/配置类操作在迭代期一律按 appmsgid 定位，不按标题；测试钉住 `--appmsgid` 解析、token 提取纯函数、fetch 重试。多处同名草稿是迭代常态，标题不是稳定标识。

**证据：** 修复版 `test-yulan --appmsgid 100020536` 输出 `preview resp: {"status":200,...ret:"0"} ✅ 预览已发送到手机`；`wechat_token_from_url_*` / `yulan_retries_fetch_when_page_refresh_aborts_it` / `parses_test_yulan_with_appmsgid` 全绿，clippy/fmt 通过。

**可迁移的部分：** 任何「按人类可读标识（标题/名称）定位资源」的自动化，在资源可能重名时都该提供按稳定 ID 直连的通道；枚举点击第 N 个按钮的日志是定位这类歧义的第一线索。

### `gates.toml` 登记了 `coverage = "selftest"`，但三道门禁的自测在 CI 里从来没被执行

**现象：** 2026-12-16 核查 `just check` 与 CI `test` job 的实际调用：8 个脚本支持 `--selftest`，`gates.toml` 里 5 道登记 `coverage = "selftest"`（`invariants` / `clean` / `ci-actions` / `xhs-evidence-selftest` / `mutants-selftest`），但 Justfile 与 workflow 里只有 `xhs-evidence` 和 `mutants` 两道真带标志；`check-invariants.sh` / `check-clean.sh` / `check-actions.sh` 跑的都是不带标志的那一条，`check-gates.sh --selftest` 在 CI 里也只跑不带标志的那条。后果不是「少跑一条日志」：把 `src/bin/check-gates.rs::check()` 整个换成返回空 `Vec`，`just check`、CI、以及 `gates.toml` 自己的对账全部照绿——三道门禁的合成破坏场景（11 / 17+2 / 4 个）一个都不会被执行，它们声称的负向覆盖是纸面事实。

**根因：** 旧判据只校两件**能力**：`script` 字段指向的文件存在、文件文本里出现 `--selftest`。登记表、脚本能力、runner 调用是三件事，规则只数到第二件，于是「登记了但没人跑」和「登记了且真在跑」在表里长得一模一样，看不出谁腐烂了。加上 CI 步骤名（`Code shape ratchet respected`）与 recipe 名（`clean`）不同名，人扫 workflow 也发现不了少了一行。这个缺口是渐进的：`xhs-evidence-selftest` / `mutants-selftest` 两条是后来为「自测进链」加的，写它们时并没有回头对账前几条到底进没进。

**修复：** ① 接线：`Justfile` 的 `invariants` / `ci-actions` / `clean` 三个 recipe 各加一行 `--selftest`（自测在前、量仓库在后），`.github/workflows/build.yml` 对应四步（含 `check-gates` 自己）改成 `run: |` 两行。② 让接线本身可守：`src/bin/check-gates.rs` 新增 `mentions_selftest` / `workflow_text` / `wiring_problems`，`coverage = "selftest"` 的脚本必须在 Justfile 与 `.github/workflows/*.yml|yaml` 各有一条**非注释**行同时出现脚本名与 `selftest` token（`--selftest` 与裸子命令 `xhs-evidence.sh selftest` 两种写法都算，因为仓库里确实在混用）；缺任一处各报一条独立原因。

**防复发：** 新判定自带 2 条 `--selftest` 场景（删 Justfile 行 / 删 workflow 行）+ 5 条 nextest 精确消息测试，其中两条专门钉住边界：注释掉的调用点不算数、`selftest` token 出现在别的脚本行上也不算数（只校「整个文件里出现过」就会被兜住）。通用一条：**凡是「登记表 + 校验器」结构，登记字段必须包含执行位置，不能只包含能力**——`invariants.toml` 早就按「守卫文件::符号 → `just check` 依赖链」做到了，`gates.toml` 这次补齐同一维度。新增门禁时照 `mutants-selftest` 的形状写：脚本、recipe、workflow 步骤、登记表四样一次到位。通用第二条：**`--selftest` 打印一句 OK 是报告，不是断言** —— 自测矩阵自己也要有可证伪的形状。三条做法照抄即可：① 让 `main` 走 `selftest(&scenario_cases())`，测试直接调这个纯函数，断「每组场景非空且都进了矩阵」（抓某组退化成 `vec![]`、抓组装时漏 `extend`）与「翻转任一期望值后 runner 必须返回 1」（抓恒 0 空壳、抓比较恒真）；② 用 `env!("CARGO_BIN_EXE_<bin>")` spawn 真二进制，钉住 flag → 退出码 0 / 1 / 2 三种契约（抓 `replace main with ()`：没有任何测试起过进程时，把门禁换成静默 no-op 一路照绿）；③ 拆完顺手 `check-clean --bless` 验债表是**降**而不是改名（本轮 35 → 34 笔）。新增门禁二进制时补一份 `tests/<name>_contract.rs`，别只写函数级单测。

另三条本轮踩过的判读纪律：① 注入回验必须**钉住基线 sha**，不能写「退回 `HEAD`」——修好之后 HEAD 已含新调用点，那条场景会静默变绿（本轮改成 `git show da2e149:…` 才重新拿到 6 条红）；② 对 `src/bin/*.rs` 跑 scoped 变异**不能带 `--lib`**，它传给 cargo 的是 `--lib`，只选库 target 的单测，bin 里的 `#[cfg(test)]` 根本不跑，整表 MISSED 是范围假象而不是测试缺口；③ **Timeout 不等于 Missed，也不等于噪声**：`--jobs 4` 把全量 2564 测试拖过 `minimum_test_timeout = 120` 会造出假超时，定性要逐条开 `outcomes.json` 的 `log_path` 看有没有 `FAILED`，然后降 jobs / 提 `--timeout-multiplier` 复跑（本轮 4 条超时复跑后降到 0，且那 4 条本身转为 Caught），不要直接把 Timeout 写进排除表换绿灯。注入 harness 本身也按项目口径写成单文件 Rust（`rustc --edition 2024 -O target/inject.rs -o target/inject`），一次性脚本也算工具；本轮先落了 python 版，在跑出任何结论之前脚本自身报错，改 Rust 重跑后才拿到数字。

**证据：** 注入回验跑在真仓库形状的拷贝上（`check-gates --root`，不是合成夹具）：删 Justfile 的 `check-clean.sh --selftest` 行 → rc=1 报 `clean` 的 Justfile 半边；只删 workflow 那行 → rc=1 报 CI 半边；把 invariants 那行注释掉 → rc=1；两处还原 → rc=0；把 `Justfile` + `build.yml` 整体退回改动前 → rc=1 且正好 6 条（三道门禁 × 两个位置），即本条记录描述的历史形状本身会被新规则抓住。`./scripts/check-gates.sh --selftest` 由 14 场景涨到 16 场景全过，真实仓库仍报「11 道门禁一致」。同树 16 步逐条复跑全 rc=0：`cargo nextest run --all-features` 2570 passed / 2 skipped、invariants 74（auto 73 / manual 1）、clean 2240 个生产函数 / 34 笔债、actions 50 处 `uses:`、`lint-docs --changed` 0 issues、`typos` 干净。变异测试四轮的实际结论（都不看脚本总结句，逐条核 `mutants.out/missed.txt` 与 `jq -r '.outcomes[].summary' | sort | uniq -c`）：第二轮 **32 = 抓住 24 / 存活 2 / 无法变异 6**，存活是 `src/bin/check-gates.rs:375: replace wired_cases -> Vec<…> with vec![]` 与 `:404: replace selftest -> i32 with 0`；拆矩阵 + 两条新测试后，8 条同形注入（`if true { return vec![]; }`，保证是断言红而非编译红）分别落在 `scenario_matrix_carries_every_group` 与 `selftest_notices_a_flipped_expectation` 上。第三轮 **34 = 抓住 22 / 存活 2 / 超时 4 / 无法变异 6**：超时那 4 条按各自 `log_path` 打开都是全量套件跑到 ~985/2564 被 SIGTERM（`--jobs 4` 撑不进 120 秒下限），恰好是四个 `-> Vec<Case> with vec![]`，同形状已在注入里证红；新存活是 `main` 上的 `replace main with ()` 与 `replace == with != in main`。补 `tests/gates_selftest_contract.rs`（6 条，全部走真进程）后 6 条注入全红且 `compile_error=false`：main 空操作 / flag 判据取反（两者都是 6 条契约测试全红）、`--root` 缺值退码 2→0、对账退码 1→0、`--root` 查找失效、BadInput 退码 2→1。第四轮复跑（`--jobs 2 --timeout-multiplier 6`，16 分钟）：**34 = 抓住 28 / 存活 0 / 超时 0 / 无法变异 6**，第三轮那 4 条超时恰好是四个 `-> Vec<Case> with vec![]`，现在逐条 Caught（`missed.txt` / `timeout.txt` 均 0 字节），两个 `main` 存活也在 Caught 名单里——`replace main with ()` 由 6 条契约测试抓住，`replace == with != in main` 额外抓住 `selftest_flag_reaches_the_matrix_and_reports_ok`。数字绑代码树 `8f00b74`（功能 `3eae63d` + `24b87ad` + 矩阵重构 `0a0ed0d` + 二进制契约 `8f00b74`；之后的文档补充只改 Markdown，不影响测试数与函数数）；合并 `origin/main` 后同一串再跑（树 `ff46e00`）16 步仍全 rc=0，口径换成 nextest 2595 / clean 2287 个函数 34 笔债 / invariants 75 条，两套数字并存不互相顶替；PR #463 squash 落到 main 为 `4606466`，落地前 CI `test` job（check-run `153574614492`）的日志里四道 `--selftest` 各真的跑了一次 —— `check-invariants.sh --selftest` 报「自测通过：11 个场景」、`check-clean.sh --selftest` 报「17 个对账场景 + 2 个计数器反向场景」、`check-gates.sh --selftest` 报「SELFTEST OK：16 场景全通过」外加「11 道门禁与 check 链一致」、`check-actions.sh --selftest` 报「selftest OK：4 个场景全过」，另有 `xhs-evidence --selftest` 12 场景与 `mutants --selftest` rc=0；同一次 run 的 `Test` 步骤是 `2595 tests run: 2595 passed, 2 skipped`，与合并树 `ff46e00` 的本地数字一致。

**边界：** ① 新规则证明「有一行非注释调用」，不证明「那次调用真的会红」——后者仍靠各门禁自测场景自己的有效性（变异测试与可视自测兜）。② 审计者自己的 `./scripts/check-gates.sh --selftest` 调用点没人对账（**2026-12-17 已闭合**：同日新条目《审计者自己的调用点没人对账》把它接进了 nextest，判据是不复用的副本，登记于 `invariants.toml` id=76；当时本节说的「只有人工评审会发现」已是历史事实）；它仍然故意不在 `gates.toml` 里（挂进表就得给自己登记「怎么证明会红」，无限递归）。③ `scripts/landed-check.sh` 与 `scripts/release-pr-check.sh` 同样支持 `--selftest`，但既不在表内也不被任何 runner 调用（人工工具），不在这次对账范围。④ 接线只到 CI `test` job 与 `just fast` / `just check`；`just fast` 因此多花约 4 秒（0.89 + 1.76 + 1.19 实测），这是有意的代价。

### 旧二进制打一场已经修好的仗：排障第一步要比版本，别先改代理和 cookie

**现象：** 2026-12-16 把一篇读书文章同步发五平台，小红书连发多次都失败：`publish-all --execute` 报 `打开发布页 Request timed out`，`xhs-publish --probe` 报「登录态不可用：请 --headed 扫码」。我按报错的字面意思排查：换本机代理 7890（curl 测发布页 HTTP 200/0.16s）、查 `xhs-session.json` 里 `acw_tc` cookie 过期时间、准备给 Chrome 加 `--proxy-server` 注入参数——全都没打到点子上，白折腾三轮。

**根因：** 本机 `target/release/moonpub` 是 **v0.4.45**，而 `origin/main` 已是 **v0.4.55**，中间隔了 8 个版本。v0.4.55 的 `src/xhs.rs` 早有整套 SPA 导航容错（`goto_creator` 加 `NAV_BUDGET_SECS` 超时、忽略 `load` 事件不来的结局、登录恢复预算 8s→53.6s），v0.4.45 一个都没有。我拿旧二进制反复试，等于在修复已经合入的代码上下功夫；报错文案（「登录态不可用」「Request timed out」）是旧版的行为，新版根本不会那样报。第一版判定「Chrome 没传代理参数」也是错的——那只会让排障方向更偏。

**修复：** 三条同时落地。① 排障第一步固定为版本比对：`moonpub --version` vs `Cargo.toml version` vs `git rev-parse origin/main`；落后就用隔离 worktree 重编（`git worktree add /tmp/<name> origin/main && cargo build --release`），主工作区的并发 WIP 一字不碰。② 换 v0.4.55 后确认它报的是新的、更准确的问题——「源内容在打包之后变过」（包只对打包那刻的源成立，返工改了 frontmatter 就得重打）与「copy-file 传结构化文案稿导致章节标题进正文、标签重复」，逐个按程序提示修正。③ 发布路径本身还有一处新版未覆盖的真实缺口：`publish_one` 与 probe 的 `page.goto(XHS_PUBLISH).map_err` 仍是裸 goto，`load` 不来就早退——抽 `goto_publish`（照 `goto_creator` 的 SPA 容错模式，加超时、忽略结局，就绪交给调用方 `wait_css(upload)` 判定），两处调用点替换，加源码守卫测试钉住。

**防复发：** ①**先看版本再看报错**：工具报的错属于它那一版，新版可能已消失；任何"这个错误该怎么绕"的思考之前，先确认手上二进制是不是最新。②**隔离 worktree 是默认动作**：主工作区有并发会话 WIP（本轮 34 处）时，编译、改代码、补文档全在 worktree 做，不混进别人的改动。③**报错的 `first_check` 字段要先读**：v0.4.55 的结构化错误明确告诉排障起点（「本地构建失败发生在开浏览器之前，查 Chrome 不会得到结果」），照它走能省掉无效代理排查。④**换工具版本后重跑全流程**：包/指纹/文案格式都可能因版本升级而变，别拿旧产物喂新版。⑤**SPA 导航容错要覆盖所有导航点**：`goto_creator` 修了不代表 `goto_publish` 也修了；守卫测试必须钉住每个调用点。

**证据：** 2026-12-16 实测：本机 v0.4.45 三次失败（publish-all 2 次 `Request timed out`、headed xhs-publish 1 次同错），本机代理 7890 下 curl 发布页 HTTP 200、google 302；比对确认 v0.4.45 无 SPA 容错、v0.4.55 有（680-720 行）；隔离 worktree 编 v0.4.55（commit eaa76cd）后，错误序列变为「源指纹过期 exit 65」→ 重打包 → 「copy-file 正文混入章节标记」→ 纯正文重打 → 「登录态恢复成功 + 发布页仍超时」。定位到 v0.4.55 未覆盖的发布页裸 goto 并修复，`publish_page_navigation_uses_spa_tolerant_goto` 单测通过（中间两次因自匹配陷阱失败并改为不含自引用文本的判据），`cargo fmt --check` 干净。**诚实边界**：修复后的真实发布尚未跑通（发布页 SPA 仍可能因其他原因卡住），本条记的是「版本误诊」这一已确认根因和已验证的代码修复，不宣称小红书已发布成功；没有跑全量测试/mutants/门禁；改动当时留在隔离 worktree、未提交未 push（2026-12-17 已由救援分支 `fix/rescue-stranded-work` 合回 main：SPA 容错 `goto_publish`、等待发布页控件 `wait_publish_page_ready`、原创声明权益弹窗 `confirm_original_modal`、`dismiss_original_overlay`；全量门禁 fmt / 严格 clippy / nextest 2619 passed / 2 skipped / check-clean / check-invariants 76 / check-gates 11 均绿，仍未重跑真机发布、也未跑 scoped 变异测试）。

**可迁移的部分：** 报错是工具那一版的世界观。一句「Request timed out」在 v0.4.45 是 SPA 导航误判、在别的版本可能是真断网，分辨它们的成本只是三条版本命令——这个成本远低于照着旧报错改三轮代理。版本比对应该排在任何排障手册的第一步。

### 快手图文真机五连坑：tab 文案、隐藏 input、相对路径、带空格的按钮、无弹窗

**现象：** 2026-12-16 用真实快手创作者账号跑 `moonpub kuaishou-publish <pkg> --execute`，进度一个接一个卡住：① 提示图文 tab 未命中，页面还停在「上传视频」；② 对页面隐藏的 `input[type=file]` 直接调 `DOM.setFileInputFiles`，CDP 返回成功但 `input.files.length=0`，等 120s 判上传超时；③ 改成拦截 file chooser 后 `change` 事件确实收到 2 个文件，页面却弹「文件读取失败 / 保存信息失败」，注入的 `FileReader` 读到 `file:01.jpg:0:image/jpeg` 并抛 `NotReadableError`，网络里 `.../upload/single/finish` 返回 `result:10001 图片上传失败`；④ 填完描述加 `--confirm-publish` 报「找不到可点的发布按钮（layout-changed）」；⑤ 换同一包重跑时 `cp-upload.kuaishouzt.com/api/upload/resume` 回 `existed:true` 后 `finish` 同样 10001。

**根因：** 五处都是「页面事实与旧假设不一致」，不是同一类 bug：

1. tab 实际文案是「上传图文」，精确匹配「图文」命不中；
2. 页面上有两个 `display:none` 的 file input，未点「上传图片」按钮前直接设 files 不触发 React 上传；真实路径是开启 `Page.setInterceptFileChooserDialog` → 订阅 `Page.fileChooserOpened` → CDP 可信坐标点击 `button[class*="upload-btn"]` → 用事件里的 `backend_node_id` 调 `SetFileInputFiles`（订阅必须在点击之前）；
3. `plan.images` 是 `package.join(rel)`，CLI 传相对路径 `pkg` 时得到 `pkg/assets/01.jpg`；Chrome 进程 cwd 与 CLI 不同，相对路径让 File 对象 size=0、不可读，页面 toast「文件读取失败 / 保存信息失败」，服务端 finish 也报 10001。`canonicalize` 成绝对路径后同一命令立刻通过；
4. 底部发布按钮是 `DIV._button_3a3lq_1._button-primary_3a3lq_60`，且 `textContent` 是「发 布」（中间有空格）；旧 JS 只查 `button, [role="button"]` 且精确匹配「发布」，全漏；
5. 同字节素材重复上传时 CDN 侧 `resume` 判重（`existed:true`），该次 `finish` 返回 10001；换一份新图片内容即成功（同包第 2 次失败、新生成的 `pkg3` 成功）。属平台侧行为，本地路径没坏。

**修复：** `src/kuaishou_publish.rs`：① `IMAGE_TAB_LABELS` 改为 `["上传图文", "图文"]` 并加测试断言；② `upload_files` 改为 fileChooser 拦截 + `click_upload_button` + 事件 `backend_node_id`，旧 marked-input 路径仅作回退；③ 新增 `upload_path_strings` 统一 `canonicalize` 素材路径；④ `FIND_PUBLISH_BUTTON_JS` 候选选择器扩到 `[class*="_button"] / [class*="ant-btn"] / [class*="publish"]` 并用 `norm` 去空白，`is_publish_button` 同步忽略空白（「发 布」→ 发布）并加测试；⑤ 点发布后若已跳到 `article/manage` 则跳过「确认/确定」弹窗盲点（新版直接跳管理页），未跳时保留原弹窗逻辑；新增 `02b_before_publish_click.png` 存证；⑥ 模块头诚实边界改为「第三方实现 + 2026-12-16 图文链路真机校准，视频链路尚未」。

**防复发：** 单测钉住 `upload_path_strings`（存在文件 → canonical 绝对路径、缺失文件原样保留）、`is_publish_button("发 布") == true`、`IMAGE_TAB_LABELS` 含「上传图文」；fileChooser 路径与四条页面事实写进函数注释与模块头，后续改选择器只改顶部常量；重复素材上传失败属平台去重，不当作成功、也不自动改素材，遇到时换新素材重打合规包。

**证据：** 2026-12-16 18:26 本机真实账号跑 `moonpub kuaishou-publish pkg3 --execute --confirm-publish` 退出码 0：「图片上传完成（2 个）」「描述已填：话题 2 个」、模式 `published-pending-review`、现场判定 `reviewing`；截图 `<包>/publish-log/00_before_fill.png`～`05_verify_content.png`（含本人账号信息，不提交仓库）里最后三张停在「视频管理 → 待发布 → 1 个作品『MoonPub 图文发布实测』审核中」。`cargo nextest run --all-features kuaishou_publish` 29 passed、`./scripts/check-clean.sh` 在预算内。边界：视频链路未真机校准；二次确认弹窗分支本次真机未走到（新版直接跳管理页），仅保留原实现。

### 台账只拦「同一篇」：同一批照片改了标题重新分批，又发了一遍

**现象：** 2026-12-15 晚上把 2025-09-06 夜行照片重新 `xhs-package` 成两篇（11+11 张）、重写标题和正文后 `xhs-publish --all --execute`，两篇都报 published。核对 `~/.config/moonpub/xhs-publish-ledger.json` 才发现同一批照片早在 2026-12-11 11:44 / 11:45 UTC 已作为旧包的两篇（18+5 张，标题《月亮、虫子和花｜9月6日夜18个瞬间》《9月6日夜｜花、虫和两块小石头》）发过：账号里出现了同批素材的两套笔记。

**根因：** 台账的内容指纹是「标题 + 正文 + 每张图文件名与字节数」，设计时把「改过文案或换过图指纹自然变，属于新笔记照发」写成预期行为。但同一份源文章重新分批（18→11+11）、改标题正文后，内容指纹全新而 `compliance.json` 的 `source_fingerprint`（源文章 + 图集 blake3）不变。台账条目此前不存源指纹，`source_fingerprint` 又只在 `plan_package` 里用于「打包后源有没有变」的复核，于是同源二次发布完全没被拦住；日常流程里也没人在打包前查台账，这是漏掉的双保险。

**修复：** `src/xhs_ledger.rs` 的 `LedgerEntry` 新增可选字段 `source_fingerprint`（`serde(default, skip_serializing_if)`，旧台账条目反序列化为 `None` 只参与内容级去重）；`SkipReason` 新增 `AlreadyPublishedFromSource`（稳定原因码 `already_published_from_source`，提示仍带 `MOONPUB_XHS_IGNORE_LEDGER=1` 出路）；`Ledger::decide` 接收可选源指纹，判定顺序为「内容指纹精确命中 → 源指纹命中 → 24h 配额」。`src/xhs.rs::run_xhs_publish` 用 `package_source_fingerprint` 读 `compliance.json`，在开浏览器之前的预循环里对「本次运行之前」的台账做判定（同一个合规包的多篇共享同一源指纹，预检在入账前完成，不会互相拦），并把源指纹写进成功条目。旧台账条目与旧版合规包（无 `source_fingerprint`）保持兼容。

**防复发：** `xhs_ledger` 单测钉住「同源改标题必拦」「内容命中优先于源命中」「旧条目无源指纹不参与源级去重」「保存 / 读取保留源指纹」；属性测试 `property_tests::xhs_ledger_source_fingerprint_blocks_repackaged_notes` 对 2,000 组随机台账钉两条：没记过的源只能因额度被拦，记过的源换任何内容指纹都必须报 `already_published_from_source`。真实二进制端到端验证（临时台账 + 真合规包）：`MOONPUB_XHS_LEDGER=… moonpub xhs-publish … --all --execute` 在开浏览器前把两篇都跳过，打印 `同一份源素材已在 2026-12-11 11:44 UTC 发布过`，exit 65。

**证据：** `src/xhs_ledger.rs`、`src/xhs.rs::package_source_fingerprint`、`src/property_tests.rs::xhs_ledger_source_fingerprint_blocks_repackaged_notes`；`cargo nextest run --all-features -E 'test(~xhs)'` 151 passed；`docs/XHS_PUBLISH_ZH.md` 失败模式表新增一行。边界：旧台账里 2026-12-11 与 2026-12-15 的 4 条历史记录原本没有 `source_fingerprint`，已在本地台账补录该源指纹；换机器 / 换账号 / 不带 `source_fingerprint` 的旧合规包仍只能靠内容指纹与配额。

### 非微信平台的浏览器失败顶着 `automation_failed`：小红书/抖音失败也让人去跑 `moonpub wechat-health`

**现象：** 2026-12-18 按《Rust 与黑灯软件工厂》讲的「反馈要指对下一步」复查错误契约，发现 `automation_failed` 这张标签仍压在几乎所有非微信浏览器路径上：`xhs-publish` 的浏览器阶段、`xhs-probe`、`xhs-analyze`、`xhs-keywords`、`xhs-skill-upload` 的浏览器阶段、`publish-all` 的任一平台失败、抖音/快手/视频号的 `*-publish` 浏览器阶段、`bili login`、`youtube` 上传。它们的 `--json` 都给自己是 `automation_failed`，`first_check` 与 `next_step` 都写「先跑 `moonpub wechat-health`：区分凭证/IP 白名单/登录态，别直接重试」——照做的 agent 会打开**微信**后台的健康检查来排**小红书/抖音**的失败，跨了平台，等于白跑一轮。同一批里 `douyin-package`、`channels-package`、`channels-image-post`、`kuaishou-package` 的本地构建失败也还挂在 `AutomationFailed`：根本没开浏览器，却被印成 `browser automation failed`。

**根因：** 12-14 那次修复（见下一条「本地构建失败借了 `browser automation failed`」）把 `BuildFailed` 拆出来时，只迁了 `photo-article` / `xhs-package` / `xhs-publish` 的预检臂，剩下的「真浏览器路径」按「先不动」保留在 `AutomationFailed`；`douyin/channels/kuaishou-package` 四条构建链与 `xhs-probe/analyze/keywords`、`publish-all`、`bili login`、`youtube` 上传也沿用了同一个兜底变体。根本问题仍是**一个错误码背着两套互斥的诊断建议**：`AutomationFailed` 的 `first_check`/`next_step` 是微信通道专属，而它的调用方早已跨到六个平台。

**修复：** ① 新增 `AppError::PlatformAutomationFailed { message }` 与 `ErrorCode::PlatformAutomationFailed`（`platform_automation_failed`，退出码 1）：`summary` 说清「非微信平台的浏览器自动化未完成」，`first_check` 明确「这不是微信通道，跑 `moonpub wechat-health` 查不出任何东西」，`next_step` 按 `command` 分派（`xhs-publish` → `moonpub xhs-publish <package> --all` 纯本地预检；`xhs-skill-upload` → 同名命令；`publish-all` → `moonpub publish-status` 看台账；`bili` → `moonpub bili login`；`youtube` → `moonpub youtube status`；其余 → `moonpub help <command>`）。`map_xhs_publish_error` 与 `map_xhs_skill_upload_error` 的 `Browser` 臂、`app_syndicate` 的全程 `platform_automation_failed` 助手、`bili/cli.rs` 的登录失败、`youtube/cli.rs` 的上传失败全部改用它；只有 `push_browser` 的微信路径保留 `AutomationFailed`。② 四条 `*-package` 构建链改走既有的 `BuildFailed`：`douyin-package` / `channels-package` / `channels-image-post` / `kuaishou-package`，`build_failed_next_step()` 补上四条的 `moonpub help <command>`。③ `ErrorCode::lesson()` 给新码挂上本条，`all_failures()` 补样本，新增逐码锚点测试 `platform_automation_failure_never_borrows_the_wechat_playbook`，`a_local_build_failure_never_borrows_the_browser_playbook` 增补四个 step 的断言。

**防复发：** 给错误码选诊断建议时按「谁的 `first_check`/`next_step`」判：凡是建议指向某个平台/通道的命令，就不许被另一平台的失败复用。新增平台自动化通道时先问一句「它失败后该跑什么命令」，答不出就说明该拆码而不是套兜底。守卫：`src/protocol/error.rs::platform_automation_failure_never_borrows_the_wechat_playbook`、`a_local_build_failure_never_borrows_the_browser_playbook`、`every_classified_code_is_in_the_registry_and_vice_versa`。

**证据：** `cargo nextest run --all-features` 全绿（见本轮 PR 证据）；`moonpub --json help errors` 出现 `platform_automation_failed`；对 `AppError::PlatformAutomationFailed` 逐命令断言 `next_step` 不再含 `wechat-health`、`xhs-publish` 给出 `moonpub xhs-publish <package> --all`。**边界**：本轮只改错误契约与映射，未真机重跑小红书/抖音发布；`push_browser` 的微信自动化仍走 `automation_failed` → `wechat-health` 不变；`docs/wiki/` 里的旧错误码表是历史快照，未改。

### 本地构建失败借了 `browser automation failed`：报错文案把排障支去了 Chrome

**现象：** `moonpub xhs-publish <pkg> --all --execute` 在台账把唯一篇目摘掉之后，打印的是 `Error: browser automation failed: 台账拒绝发布，本次未打开发布页：…`，退出码 1（2026-12-14 用 `main`（`9286076`）单独编出的二进制实测，命令与输出见证据）。这句话里三个词全是错的：没启动 Chrome、不是自动化、也不是「发布失败」。`--json` 更坏：它给 `code:"automation_failed"`、`first_check` 与 `next_step` 都是 `moonpub wechat-health`——一台机器可读的代理照做，会去查**微信**后台的健康度来排**小红书**台账的拒绝，连平台都错。同一张 `AutomationFailed` 标签当时还压在另外三条纯本地路径上：`photo-article` 的 `--group` 取值不合法、`photo_article::build` 读不到照片目录、`xhs_package::build_package` 找不到台账里的卡片图。

**根因：** `AppError::AutomationFailed` 被当成「其余错误的兜底」在用。`src/app.rs` 六处 `map_err(|m| AppError::AutomationFailed { message: m })` 里四处根本没开浏览器。往契约层看，`automation_failed` 的 `first_check` 是「先跑 `moonpub wechat-health`：区分凭证/IP 白名单/登录态」，`next_step` 也是它，退出码归 1——**这一整套建议都是从「这是浏览器/通道问题」这个前提推出来的**，前提错了，用户照做就是白跑一轮。根子在一个类型上：`xhs::run_xhs_publish` 返回 `Result<XhsReport, String>`，一个 `String` 同时装「预检拒绝」和「会话内失败」两段完全不同的成因，调用方无从分辨，只能全贴同一个标签。

**修复：** ① 新增 `AppError::BuildFailed { step, message }` 与 `ErrorCode::BuildFailed`（`build_failed`，退出码 65）：文本自带「this is a local build step — no browser was involved」，`first_check` 明说「查 Chrome 不会得到任何结果」，`classify()` 按 `step` 给不同的下一步（`photo-article` → `--dry-run` 重跑；`xhs-package` / `cards` → `moonpub cards <article.md> --png`；`xhs-publish` → 不带 `--execute` 的纯本地预检）。② `run_xhs_publish` 的返回类型改成 `Result<XhsReport, XhsPublishError>`，`XhsPublishError::{Preflight, Browser}` 两臂——**分界点不是约定，是函数体里 `cdp::run` 的调用位置**：`Preflight` 只在它之前产生（包预检、合规门禁、台账指纹、台账拒绝四段），`Browser` 只在它之后产生。③ `src/app.rs` 按臂分派回两个错误码；真浏览器路径（`run_xhs_probe` / `run_xhs_analyze` / 发布会话内部）保留 `AutomationFailed` 不动。

**防复发：** 凡是「先本地预检、再碰外部通道」的命令，返回类型必须自带阶段标签（enum），不许 `Result<T, String>` 两段混装——这条写在类型上，编译器替我记着，不靠 review 眼神。新增 `ErrorCode` 必须同时补 `all_failures()` 里能产生它的样本和本文档的真实标题（见「新增错误码必须同时补一条能产生它的失败样本」），否则注册表双向对账与 `every_lesson_reference_points_at_a_real_heading` 会红。**已知的不精确**：`--group` 写错值是用法错（该 2），现在搭在 65（数据错）上——两者处置方向一致（改输入、别重试），不为它单开一个码，已写进 `ErrorCode::exit_code()` 的不精确清单。

**证据：** 同一台机器、同一份输入，复算脚本 `writing/assets/2026-12-14-card-fit/collect-evidence.sh`（合规包由 `smoke/demo-cards.md` 现场生成，台账用 `MOONPUB_XHS_LEDGER=<临时文件>` + `MOONPUB_XHS_DAILY_CAP=1` 强制拒绝，全程不碰真实账号，也进不了 `cdp::run`）。修前（`main` `9286076` 的 worktree 二进制，`evidence/12-13-*.txt`）：`Error: browser automation failed: 台账拒绝发布…`，`rc=1`，`--json` 是 `automation_failed` + `first_check`/`next_step` 指向 `moonpub wechat-health`。修后（`evidence/04-05-*.txt`）：`Error: xhs-publish failed: 台账拒绝发布…` + `this is a local build step — no browser was involved`，`rc=65`；`--json` 给 `code:"build_failed"`、`exit_code:65`、`next_step:"moonpub xhs-publish <package> --all"`。两次都在 `cdp::run` 之前返回——该 `return Err` 在修改前后源码里都位于 `cdp::run(async move {` 之前，可复算。还有一条反例被一起钉住：不带 `--execute` 时台账根本不参与判定（`rc=0` 什么也没拦，`evidence/03-publish-no-execute.txt`），所以复现必须带 `--execute`。

### 卡片排版模型按 0.62em 折算 CJK 字宽：386 字的一节它选 40px 说「装得下」

**现象：** `moonpub cards <article.md> --png` 的溢出提醒对纯中文正文系统性漏报。一节 386 字的正文，`card_html::overflows()` 判 `false`，命令退出码 0、HTML 照写、PNG 照截；而 `.card` 是固定 1080×1440 的盒子，超出的部分落在画布外，截图只截画布——少掉的那几段不会报错，只会出现在手机上。把修前二进制（`main` `9286076`）吐出的那张 `04.html` 拿去给 Chrome 量：`.card` 实际溢出 **734px**（`main` 高 1536px），而 `04.png` 就躺在那里，和四张正常的卡长得一样。更麻烦的是下游：`xhs-package --cards` 只读 `manifest.json`，不看 `cards --png` 的退出码，残目录会被当成成品打包发出去。

**根因：** 排版模型和浏览器对「一行放几个字」的理解差了 1.57 倍，而且是两处同时乐观。① 宽度：`chars_per_line = floor(840 / (font * 0.62))`，0.62 是给中英混排取的折中系数，但纯中文正文的 CJK 字宽就是 1.0em——40px 时真实每行 840/40 = 21 字，模型算成 33 字。于是 `fit_font(386 字)`（`need = 386 + 386/12 = 418`）试到 40px：容量 `33 × floor(980/(40×1.6)) = 33 × 15 = 495 ≥ 418` → 报「装得下」；按真实字宽要 19 行 × 40 × 1.6 = **1216px**。② 高度：`TEXT_HEIGHT = 980` 是拍出来的，既没扣标题占的行数也没扣页眉页脚——实测一张 1 行标题的内页卡，`main` 只有 **791.77px**（2 行标题的封面卡 679.53px）。**但真正的根因是判据选错了**：拿估算值当放行条件。估算永远可能错，而「文字有没有掉到画布外」是一个浏览器就能回答的问题。

**修复：** 两件事，缺一不可。① **让模型按真实排版算**：`char_em` 区分 CJK 1.0em / ASCII 0.55em，`break_units` 按 `word-break: keep-all` 的断行单元（中文逐字、英文整词、数字串成块）排布，`overflow-wrap: break-word` 兜超长词，`available_height(head_px, head_lines)` 按标题行数扣真实预算；并且**先把 Markdown 渲染成实际文本再量宽度**（`rendered_text`：`render_inline` → 摘标签 → 还原 `&amp;` `&lt;` `&gt;` `&quot;` `&#39;` 五个实体），否则 `**` 和 `&#39;` 会被算成幽灵宽度——同一段 73 字带粗体的正文，渲染后 Chrome 排 5 行，按原文量排 6 行。② **让浏览器说了算**：`cover::capture_html_png_measured` 在同一次 headless Chrome launch 里注入探针、`--dump-dom` 顺带回传 `.card` 的 `scrollHeight - clientHeight`（零额外耗时），超出画布就是硬错误 `AppError::CardOverflow`，逐张印出卡号与溢出像素，并把上一轮成功留下的 `manifest.json` 一起删掉。估算从此只用来选字号，不再当放行判据。

**防复发：** 三个口径钉死在注释与测试里。(a) 溢出量 `.card` 自己的 `scrollHeight - clientHeight`，不能量 `documentElement`——健康的卡也有固定 87px 的假溢出。(b) 行数用 `getBoundingClientRect().height / computed line-height`，不能用 `Range.getClientRects().length`：实测它对 `text-align: justify` 的段落虚高（真 2 行报 5 行、真 5 行报 11 行）。(c) 单测期望值必须是 Chrome 实测字面量或手算常量，不许从被测常量推导——`src/card_html.rs::MEASURED` 那 13 行是从 `--dump-dom` 输出直接抄进来的，改 `TEXT_WIDTH` 或改字号阶梯只会让它说「模型与浏览器不再折在同一行」，不会变绿。浏览器截图部分按项目纪律不进单测假装覆盖，靠真跑 `moonpub cards <md> --png` + `cargo run --quiet --bin card-fit-lines --`（旧 `lines.py` 已删除）复核。

**证据：** 全部可复算，脚本与日志在 `writing/assets/2026-12-14-card-fit/`（`bash verify-fit.sh`）。**修前（`main` `9286076` 的 worktree 二进制，`evidence/14-15-*.txt`）**：同一条 `moonpub --articles . cards de-ruodian.md --png` 给 `rc=0`，摘要印 `cards: 4` 而下一行印 `5 files, 01 is the cover`（两套数并存），`04.png` 与 `manifest.json` 都在；拿这批旧 HTML 跑 `lines.py`（已删除，现为 `card-fit-lines`）→ `04.html` 是 `over=734 main=1536`。**修后**本机真跑好文章（`moonpub cards renxing-cards.md --png`）：`rc=0`、7 张 PNG、零警告；`card-fit-lines` 逐张复核 12 张卡其中 11 张 `over=0`，`main=791.77`（内页 1 行标题）/ `679.53`（封面 2 行标题），13 个元素模型与实测不一致数为 **0**（`card-fit-compare` 输出 `# 不一致元素数: 0`）。第二份夹具 `de-ruodian.md`（含 `:::intro`、引文、`---`、列表、粗体）同样 13 个元素 0 不一致，两组合计 26 个——其中包括 3 个 `li`（实测可用宽 796px）与封面 38px 的 `.sub`，都是模型原先没建模的形状。把第 4 节扩到 386 字后重跑：`rc=65`，打印 `card 04 spills 170px past the canvas (text is cut off)`；目录里预先留一份上一轮成功的 `manifest.json` 再跑，同一条错误多出一行 `removed the stale manifest.json so no downstream step packages this partial set`，`04.png` 与 `manifest.json` 双双消失（`01/02/03/05.png` 保留）。同一份 `04.html` 用 `card-fit-lines` 复核 `over=170 main=972.56`、`p` 19 行 @32px，与新模型预测 19 行一致（旧模型是 40px 判装得下、1216px 真实需求，新模型降到 32px 仍差 170px——同一节字就是装不进一张卡，现在会说出来）。`cargo nextest run --all-features card_html` 全绿（含实测驱动的新测试，替换掉原先从字号阶梯自推的旧断言）。

### 写进门禁理由的秒数是谎话：墙钟量的是 CPU 争用，不是代码

**现象：** `image_frame` 抽取那轮（PR #396）为了证明「为什么只留一枚生产画框 golden、其余六枚用小画框」，在 `PROGRESS.md`、`docs/ARCHITECTURE_BOUNDARIES_ZH.md`、`invariants.toml` id=63 的 `why`、`src/xhs_package.rs` 注释四处写下了一组成本数字：小画框六枚 23.85 秒 / 生产画框六枚 165.66 秒 / 单条 golden 60.04 秒 / `keep` 0.69 秒 vs `fill` 12.46 秒。下一轮在同一条测试上掐表得到 **11.449 秒**，同一段端到端重编码独占跑 **3.687 秒**、四条并发跑 **20.281 秒**。四处数字与实测差 5 倍上下，且互相不自洽（`fill` 12.46 秒比 `keep` 贵 18 倍，而两者滤波差异撑不起这个比）。

**根因：** 这些是墙钟，取自一台 12 核 `Mac14,10`，当时 `uptime` 报 `load averages: 13.85 35.46 73.90`。`ps` 查到**另一个会话的 cargo-mutants 正在跑**（`cargo-mutants` 主进程 + 多个 `moonpub-*` 测试二进制各占 60–75% CPU）。也就是说：同一段代码，负载高的批次测出 60 秒，负载低的批次测出 11 秒，差值几乎全来自争用，与改动无关。更糟的是它被写进了**门禁理由**——「因为生产画框贵到 165 秒所以只留一枚」这句一旦不可复现，后来人既没法复核，也没法判断该不该放宽，只能选择相信。这与本文档另一条「测试通过」是一句会过期的声明，除非它绑定了产生它的源码是同一种病，只是把「源码」换成了「机器状态」。

**修复：** 把「为什么这么设计门禁」的理由从时间换成**结构事实**，四处同步：生产画框 1080×1440 = 1,555,200 像素、小画框 240×320 = 76,800（20 倍面积差），`pad` 另加 1,555,200 次 `put_pixel` 铺画布；`keep` 走 `thumbnail`、`fill` 走 `resize_to_fill(Lanczos3)`，相对贵贱从实现读得出。旧数字不静默删除，而是在 `PROGRESS.md` 与 id=63 的 `why` 里显式留作**作废记录**（写清取自哪台被污染的机器、复测差多少），否则下一个人不知道它曾经存在、会以为从没有人量过。实测的 11.449 / 3.687↔20.281 保留为「墙钟不稳定」的证据，而不是作为新的成本结论。

**防复发：** 门禁理由、注释、文档里**不写墙钟秒数当结论**。要写成本，只允许两类：① 可从代码读出的结构量（像素数、循环次数、复杂度）；② 附带复现条件的实测（机器、并发度、负载）。任何「因为慢所以少测」的论证若只有秒数，先把 `uptime` 的 load average 一起记下来；load 明显高于核数时这个数字不可用。同理，**引用自己上一轮写的数字前必须复测**——本轮的错不是算错，是沿用了一次污染测量。

**证据：** `uptime` → `12` 核 / `Mac14,10` / `load averages: 13.85 35.46 73.90`；`ps` 输出见 `cargo-mutants`（PID 65034）与 `cargo-mutants-mp-imgpost-fxpa59.tmp/.../moonpub-*` 多个进程各 60–75% CPU。同一条 `xhs_package::transcode_bytes_match_the_pre_refactor_build` 在**代码基本未变**的同一棵树上实测三个数字：单跑 **11.449 秒**、八条并发批 **74.860 秒**、全量 2195 条批 **91.574 秒**（原记录 60.04 秒）——**差 8 倍而代码相同**，这一条对照就是本结论最硬的证据。kuaishou 端到端重编码独占 3.687 秒、`cargo nextest -E 'test(kuaishou)'` 四条并发时该 golden 报 20.281 秒（差 5.5 倍）。本轮重跑全量门禁时 `uptime` 已到 `load averages: 114.39 142.84 163.89`。改动见本分支 `PROGRESS.md` 与 `invariants.toml` id=63 的 `why`。

### 「只有一份判据」落地当天就是假的：抽层交付了能力，没交付约束

**现象：** `invariants.toml` id=63 的标题写着「画框重编码只有一份判据」，PR #396 已合并、CI 五道全绿、`check-invariants.sh` 通过。合入后紧接着落地的 #394 `src/kuaishou_package.rs` 自带了一份 `transcode_image`：同样的 1080×1440、同样的 q88、同样的 `thumbnail`、同样的 `w > 0 && h > 0 && w <= FRAME_W && h <= FRAME_H`。`grep -l image_frame origin/main -- src` 只有 `xhs_package` 一个消费者——**抽层的收益一分钱都没兑现在主线上**。

**根因：** 机检只覆盖了一半。`tests/module_boundaries.rs` 的 `LEAVES` 清单禁的是「底座反向 import 业务模块」这个方向，不禁「业务模块自己再写一份底座」。新平台包不 import `image_frame` 也能全绿，于是那条红线**从头到尾无人机检**，登记进 `invariants.toml` 只能证明「有一条守卫符号存在」，证明不了它守的是标题那句话。另外两个候选者靠甄别排除：`channels_package.rs` 只 `fs::copy` 视频、`channels_image_post.rs` 只读尺寸做探针，都不算重复；`image_prep.rs` 有第三处 `JpegEncoder::new_with_quality`，但它做的是「把图压进 1 MB 上传预算」（迭代缩小 + 质量梯度 + PNG 回退，产出 `Vec<u8>` 而非固定画框文件），是**另一条契约**，合法保留。

**修复：** `kuaishou_package` 改为消费底座（`image_frame::transcode(src, dst, FRAME, JPEG_QUALITY, Fit::Keep, BG)`），删自带的 `JpegEncoder` / `GenericImageView` 导入、`FRAME_W`/`FRAME_H` 与那条手写 `dims_ok` 谓词（改用 `Fit::Keep.dims_ok`）。新增反向守卫 `tests/module_boundaries.rs::only_one_module_owns_the_framed_jpeg_encoder`，扫 `src/` 非测试代码里的编码器构造点，白名单只有 `image_frame` + `image_prep`（附简要理由），登记 `invariants.toml` id=73（合入 #405 时由 66 抬号，YouTube 占下 66）。

**防复发：** **新建共享模块时，同一次改动里必须配一条「不许有第二处」的反向守卫**，并且它得能因「真违规」和「匹配模式失效」两种情况都红（双注入验证）。只写「底座不得依赖业务」这种单向约束，等价于只修了向上的楼梯、不管旁边的房子。区分**纯重复**与**分叉**才能定修复风险：本轮四种输入形状（1150×900 / 1080×1440 / 2000×400 / 100×80）产物 blake3 与底座 `Fit::Keep` **全等**，所以是纯重复（维护成本），不是分叉（用户可见漂移），可零产物风险合并——这个结论必须实测，读代码推不出来（我推错了：以为底座 `Keep` 是 `resize(Lanczos3)` 与 `thumbnail` 滤波不同所以字节已漂，实际底座里 `Fit::Keep => img.thumbnail(...)` 就是同一个调用）。顺带撞出一个底座既有行为：`Fit::Keep` 会把 100×80 **放大**到 1080×864（`thumbnail` 并非只缩不放），xhs 与 kuaishou 同时继承，是否期望语义属产品判断，本轮不改。

**证据：** 探针 `zz_probe_kuaishou_vs_image_frame` 实测输出：`big-1150x900 same=true aca3aad7bd05` / `exact-1080x1440 same=true dad04e477f86` / `wide-2000x400 same=true 72dc81a04b25` / `tiny-100x80 same=true 9e325eb1a83b (1080x864)`；端到端 golden `assets/01.jpg` = (1080, 845) / 1174242 字节 / blake3 `aca3aad7bd05c91091650c1faf2bc172458d575ddf9387570ba91da3dc1de114`，前 12 位与探针交叉吻合。双注入：在 `kuaishou_package` 加一处编码点 → 守卫红且点名 `["kuaishou_package"]`、输出修法；把匹配串改成不存在的 `…_TYPO` → 守卫红并报「本测试的模式已失效而不是通过」。修后 `cargo nextest -E 'test(kuaishou)'` **10/10 PASS**，产物逐字节不变。另：本条本身也是「抽层时没建守卫」的反面教材，所以 `docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 末尾补了一节把这句话写进设计文档而不只留在日志里。

### 自建 HTTP 夹具的「绿」可以是假的：继承的 `O_NONBLOCK` 与被短路的探测分支

**现象：** 给 `preflight --links`（`src/linkcheck.rs`）写本地 HTTP 夹具时，`head_rejected_falls_back_to_get` 报 `fixture: Resource temporarily unavailable (os error 35)` 失败，而同一份夹具在其它测试里全绿。同时还有更安静的一件事：`capped_links_are_reported_not_dropped` 断言「只探 2 条、其余报为跳过」并 `assert!(report.problems().is_empty())`，**实际一个请求都没发出去**——它绿着，但什么都没测。

**根因：** 三层，都不在业务代码里。① **macOS/BSD 上 `accept()` 返回的 socket 继承 listener 的 `O_NONBLOCK`**（Linux 不继承），于是 `set_read_timeout` 被忽略、首次 `read` 直接返回 `EAGAIN`；测试是否通过取决于「客户端字节到得够不够快」，是 flaky by construction。② **策略写进了机制层**：`is_excluded` 在 `probe_url` 内部判定，而本地夹具必然监听 `127.0.0.1`，每条链接都被短路成 `Excluded`——HEAD/GET 回退、超时分类这些探测分支**从来没被执行过**。③ 单线程 `accept` 循环：`HttpReply::hang()` 要在服务端 sleep 制造读超时，会把后面的连接全堵住（把 `404` 误判成 `timeout`），而且被串行化的完成顺序等于到达顺序，「按文档顺序输出」的测试彻底失去判别力。

**修复：** ① accept 出的连接显式 `stream.set_nonblocking(false)`；② 「谁不探」上移到 `check_links`（先按排除表分区，再对可探集合按 `max_links` 截断），`probe_url` 只管「怎么探」，并把回环排除做成 `LinkCheckOptions.exclude_loopback` 开关（生产默认 `true`，测试传 `false`）；③ 每连接一个 `thread::spawn`。夹具从 `linkcheck::tests` 上提到 `src/lib.rs::test_helpers::HttpFixture` 共用，避免下一个需要打网络的测试再抄一份简化版（抄一份就会把这三个坑重踩一遍）。

**防复发：** 夹具的断言必须包含「请求真的发出去了」：`assert_eq!(fixture.hits().len(), 2, "cap 必须真的只发 2 次；这里为空意味着整个探测被悄悄短路了")`，反向也要：`assert!(fixture.hits().is_empty(), "排除必须是「不发请求」，而不是发了再说跳过")`。**只看报告结构的断言对「发了但结果被丢」和「根本没发」两种漏网都是盲的**。报告里的计数也一样：`N link(s) probed` 必须是 `findings.len() - excluded`，否则同一行会自相矛盾（「3 条已探 …… 1 条未访问」），而这一行是唯一会被用户读到的东西。契约已写进 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的「外链可达性探测（linkcheck）」节，零出站与 warn-only 两条守卫登记 `invariants.toml`（id=58/59）。登记表本身还有一条：手工解 `invariants.toml` 的合并冲突时，**只有 `check-invariants` 会红**——`taplo fmt --check` 不查重复键，漏掉一个 `[[invariant]]` 头得到的仍是「格式正确但解析失败」的文件（本轮报 `duplicate key \`also\` in table \`invariant\``）。所以变基后必须真跑一次`check-invariants`，不能拿`taplo`绿当结论；上游若已把某个 id 用掉，本分支两条下移时要同步改完所有引用（`ARCHITECTURE_BOUNDARIES_ZH` / 本文件 / `PROGRESS` / 提交信息）。

**证据：** 变异对照三次全部「只有目标红」：把 `"warn"` 改成 `"fail"` 只红 `link_checks_warn_but_never_fail_the_gate`；把 `if options.check_links` 改成 `if true` 只红 `preflight_without_links_stays_offline`；把 `exclude_loopback: true` 改成 `false` 红 3 条（含 preflight 层）；把 probed 计数改回 `findings.len()` 只红 `preflight_links_check_needs_the_flag_and_never_blocks`。修 ① 前该失败在本机可稳定复现；修后 `silence_becomes_timeout_not_unreachable` 靠 `hang()` + 700ms 读超时稳定得到 `Timeout` 而不是 `Unreachable`。本批次测试数量与行覆盖见 `PROGRESS.md` 的 2026-12-14 条目（`./scripts/coverage.sh` 实测）。

### 恢复登录态时把瞬时 `/login` 判成「未登录」：等状态，不等域名

**现象：** 2026-12-13 真实账号上，`moonpub xhs-publish /tmp --probe` 与新加的 `moonpub xhs-analyze` 都报「小红书登录态不可用」，而 `~/.config/moonpub/xhs-session.json` 里的 16 条 cookie 明明没过期（`web_session` 有效到 2027）。用户视角是「昨天还能发，今天什么都没改就说我没登录」——照提示重新扫码，扫完还是同一份 cookie，等于白扫。

**根因：** `src/xhs.rs::restore_session` 恢复 cookie 后用 `cdp::wait_url_with(page, "creator.xiaohongshu.com", 8)` 等页面就绪，判据是「URL 含这个域名」。而真实 profile 下恢复登录态的 URL 序列是 `chrome://new-tab-page/` → `https://creator.xiaohongshu.com/login` → `https://creator.xiaohongshu.com/new/home`：`/login` 也含这个域名，轮询刚好抓到那一瞬间就返回，「URL 命中」被当成了「已登录」，实际判反。**根因不是 cookie 失效，是把「URL 匹配」当成了「状态匹配」**——登录态是一个状态（URL 不含 `/login`），不是一个域名前缀。

**修复：** `restore_session` 改用同一模块里已有的 `wait_logged_in(page, 8)`（轮询到 `xhs_logged_in(&url)` 为真，即 URL 不含 `/login`；超时返回空串再判），并在函数里写下 URL 序列与后果的注释。修完同一台机器、同一份 cookie：`xhs-analyze --limit 20` 读到 20 篇真实笔记（跨 2 页，账号笔记总数 1057），`xhs-publish /tmp --probe --json` 回到 `logged_in: true`（`ready:false` 是已知现象：发布页默认停在视频 tab，缺标题/正文）。

**防复发：** 判定登录态只能等「已登录」这个状态，不许用「URL 含某域名 / 某路径」的轮询——中间态永远可能经过目标域名。已写进 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的「小红书账号诊断」节与 `src/xhs.rs` 的行内注释。**本条无机器守卫**：`restore_session` 需要真实浏览器与真实 profile，单测覆盖不到，只能靠 review 加真实二进制复验；任何改动 `ensure_login` / `restore_session` / `wait_logged_in` 的提交都必须附一次真实账号的 `--probe` 结果。

**证据：** 2026-12-13 本机实测（`~/.config/moonpub/` 下真实登录态；排查时 `ps` 无进程占用 profile，只有一个失效的残留 `SingletonLock`）。定位用的临时探针（完全模拟 `open_browser`：复用首个已有页面 + stealth）抓到上述三段 URL 序列后即删除，未留在仓库里——所以「URL 序列」这条证据只存在于当时的输出，可复现的方式是同一台机器再跑一次 `moonpub xhs-publish --probe --headed`；修复前后两次真实二进制输出如上。

### AI 调用失败被报成 `push_failed`：一个 provider 拼错就把人送去 `moonpub wechat-health`

**现象：** 三种形态，共同点是「报错把人支到别处去查」。

一是配置写错。`moonpub.toml` 的 `[ai] provider` 拼成 `deepseekk`，`--json` 报的是 `code: "push_failed"`、`exit_code: 1`、`next_step: moonpub wechat-health`，`error.lesson` 还指着「微信 IP 白名单失败可能来自公网出口漂移」——**一次网络请求都没发出去**，却被诊断成一个微信通道问题。

二是 key 失效。`DEEPSEEK_API_KEY` 填一个假值真打上去，平台在响应体里写了一整句 `Authentication Fails, Your api key: ****-key is invalid (request_id: ...)`，用户看到的只有 `AI API request failed: HTTP status 401`。额度用尽、key 无效、被限流三者的处置完全不同，而报错里那句话本来就有答案，是**我们把它扔了**。

三是静默写坏文件。模型撞输出上限（`finish_reason: "length"`）时，`polish` / `expand` / `ship --ai` 拿到半篇文章照样 `fs::write` 覆盖用户原文，命令报成功，用户直到重读才发现结尾断了。

同一族的第四种形态更彻底：HTTP 200 + `content: ""` + `finish_reason: "stop"`（额度耗尽 / 被拦截时部分网关的返回形状），落盘的不是半篇而是**空文件**，命令照样报 `polished`。它不是本轮设计出来的，是跑变异测试时被一个存活变异体带到这条路径上才发现的，见下一节。

**根因：** 三层叠在一起，每层单看都像「小事」。

① `src/ai.rs` 的失败一律塞 `AppError::PushFailed`——当初只是「有个变体能装下这句话」。但 `ErrorCode` 不是标签，是给调用方的**路由表**：每个码带 `first_check` / `next_step` / `lesson` 三件，`push_failed` 那三件全压在微信通道（凭据 / IP 白名单 / 登录态）。AI 失败借它的码，等于把人送到一个没有答案的空房间。同一条判据 ARCHITECTURE_BOUNDARIES 里已经写过（「参数错误与通道错误必须分开」），`bili_api` 也早就因为同样的理由和 `push_failed` 分了家——**分家只做了一半，微信和 B 站各自独立，AI 却被并进微信那一堆**。

② 错误路径写的是 `format!("AI API request failed: {e}")`，`ureq` 的 `Display` 只给状态码，响应体从头到尾没被读过。微信（`wechat.rs::parse_response`）和 B 站（`bili/client.rs::http_failure`）两条链路早就统一走 `http_client::error_status_and_body()` 把体里的业务码带出来，AI 是漏网的那一个通道。

③ `finish_reason` 被解析进 `AiReply` 之后没有任何消费者——字段在、读它的人不存在，于是「截断」在类型系统里是一个合法值，在业务上是一个成品。

**修复：** 四条，都收在既有形状里，不发明新机制。

1. **专属错误码三分**：`ai_config_invalid`（provider 名不认识——请求没发出去，sysexits `78` 配置）、`ai_request_failed`（发出去了但平台拒绝——`1`，因为限流 / 额度 / 网络多种成因在 `ErrorCode` 这层分不开，按退出码契约不许给专属码）、`ai_output_truncated`（输出撞上限——`65` 数据错）。三者的 `first_check` 各说各事：配置那条明写「这一次请求根本没发出去，查网络和额度都是白费」。顺带修掉同一类的第四个漏网：缺 key 原先报 `missing_value`（退出码 `2`、first_check 让人去核 `moonpub help <command>` 的 flag 顺序），现在报已有的 `missing_env_var`（`78`）——环境变量缺失不是命令行漏参数。
2. **平台原因必须带出**：`send_ai_request` / `generate_image` 改走 `error_status_and_body()` + 新的纯函数 `provider_failure_reason(status, body)`——能解析成 JSON 就取 `error.message` 并附 `(code: ...)`，解析不了按 `response_body_is_markup()` 分「回的是页面（登录墙 / 限流页 / 门户劫持）」与「不是 JSON」，预览一律先过 `scrub_url_credentials(body_preview(.., 200))`。传输层失败没有状态码，就报原因文本、**不编一个 HTTP 数字**。
3. **截断不当成品**：`parse_chat_response` 对 `finish_reason ∈ {length, content_filter}` 硬失败，报错带真实上限和产出 token 数（`the model stopped after 4096 output tokens, at the 4096-token output ceiling set by moonpub`）和一句「nothing was written」；未知或缺失的 `finish_reason` 一律放行——不同网关的枚举不一样，把它当白名单会让正常回复被判坏。
4. **回执 + doctor**：成功调用往 stderr 打一行 `ai: model=X finish=stop tokens P+C=T`（借鉴 MoneyPrinterTurbo 的「阶段结果与费用可见」），只印平台真说过的字段，缺哪项就不印哪项。`moonpub doctor` 补 `ai_status:` 行（文本与 `doctor/v1` 字段），报当前 provider / model / key 出处；`first_check` 说「先跑 `moonpub doctor`」的两条码，doctor 必须真的能回答那句话，否则指路就是谎报。
5. **空正文不是落盘许可**（变异测试带出来的，见下一节）：`parse_chat_response` 对 `content.trim().is_empty()` 报 `ai_request_failed`——**不新增码**，「平台答了但答的是空」和「平台拒了」的处置完全一样（查 key / 额度 / 模型，退出码 `1`）；`ai_workflow::write_article_content` 在动用户文件之前再拦一次。两道不是冗余：前者管「平台说了什么」，后者管「我们要不要写文件」，而测试接缝 `set_test_ai_response` 恰好绕过前者，只有后者拦得住。

**防复发：** 三条，都已登记成红线（见 ARCHITECTURE_BOUNDARIES「结构化输出与错误契约」）。

- 新增一条**通道**（AI / 微信 / B 站 / 小红书）的错误时，先问「这个码的 `first_check` 说的是我这次做错的事吗」。答不上来就是码选错了，改码而不是改文案。
- 报外部服务失败时，**状态码 + 平台自己写的原因**必须一起出来；只报 `HTTP 401` 等于把最有价值的那个字节扔了。原因来自服务端，就是不可信输入：进报错之前必须过脱敏与截断，且不许把响应体原样 dump。
- 「解析出来的字段有人消费吗」要当成一条检查项。`finish_reason` 这类平台状态字段，解析进结构体却没人读，等价于「我们假装它总是成功」。

**证据：** 2026-12-14 真机注入（同一台 macOS，零真实凭据；`target/debug/moonpub` 由本轮工作树 `cargo build` 产出）：

- provider 拼错（`--config` 指向只写 `provider = "deepseekk"` 的配置，三个 key 变量 `env -u` 清空）→ 修前 `push_failed` / exit 1 / `next_step: moonpub wechat-health` / 微信 IP lesson；修后 **exit 78**、code 是 `ai_config_invalid`、`next_step: moonpub doctor`、first_check 直接指向 moonpub.toml 的 `[ai] provider`，全程零网络请求。
- 无效 key 真打 401 → 修前 `push failed: AI API request failed: HTTP status 401`；修后报错正文是 **`AI provider request failed (HTTP 401): Authentication Fails, Your api key: ****-key is invalid (request_id: ...) (code: authentication_error)`**、exit 1、`next_step: moonpub doctor`、带本节 lesson 指针（`moonpub --json` 输出实测）。
- `moonpub doctor` 与 `--json doctor` 用同一份坏配置 → 文本新增一行 ai_status，内容逐字是 ``provider `deepseekk` is not supported (use deepseek or openai)``；JSON 同名字段存在，exit 0。
- 测试：`src/ai.rs` 13 条纯函数测试（截断两态、上限数字进文案、未知/缺失 `finish_reason` 放行、HTTP 200 + error 体内联、回执四态、平台原因五态含「传输失败不含 HTTP 字样」「URL 密钥被抹」「HTML 体只给预览且 ≤210 字符」），另把 `default_api_key_errors_when_unset` 从 `is_err()` 收紧成断 `MissingEnvVar("DEEPSEEK_API_KEY")`；`src/app.rs` 3 条 `ai_status_with` 分支、`src/protocol/doctor.rs` 2 条接线、`src/protocol/error.rs` 退出码互斥补 3 条断言。全量 `cargo nextest run --all-features` 的最终数字见 `writing/operations/2026-12-14-*.md`（绑被测树，不在这里手抄）。
- **仍未取证的部分**：成功调用的 stderr 回执**没有真机证据**——本机 shell 的 `DEEPSEEK_API_KEY` / `OPENAI_API_KEY` / `AI_API_KEY` 全部 unset 且无 `~/.moonpub.env`，只有 `receipt_line` 的纯函数测试。准确的说法是：本仓有 AI 接缝 `set_test_ai_response`，但它挂在 `call_ai` / `call_ai_with_images` 的**入口**（`src/ai.rs:263-266`、`295-298`），返的是清洗后的正文，**绕过** `send_ai_request`，所以 `send_ai_request` 本体（含 `provider_failure_reason` 的调用点与 `receipt_line` 的打印点）在单测里一行都没跑过；而它确实没有 base_url 覆盖可注入（`src/ai.rs:5-6` 是两条硬编码常量）。**不得**据本条宣称「回执已在真实调用上验证」；能说出口的是「落盘那一侧的失败行为有端到端测试」（`src/ai_workflow.rs::a_blank_ai_reply_never_blanks_the_article_file`）。

### 存活变异体不一定是测试缺口：它把我带到一个能清空用户文章的 bug 上

**现象：** 本轮改完 AI 通道后跑 scoped 变异测试，开头两个都是 `MISSED`，而且同一条位置：`replace send_ai_request -> Result<String, AppError> with Ok(String::new())` 和 `with Ok("xyzzy".into())`。按惯例这是「函数要网络、单测不可达」那一类，但该查一下「这个改法在真实世界对应什么」：`send_ai_request` 返回空串——而 `parse_chat_response` 只看 `content` 是不是字符串、`finish_reason` 在不在「已知残缺清单」里，并不看它是不是空的。于是部分网关返 HTTP 200 + `content: ""` + `finish_reason: "stop"`（额度耗尽 / 被拦截时的形状）时，`polish_article` / `expand_article` / `write` / `draft_from_inbox` 拿到返回值就直接落盘——**用户的文章文件被清空，命令返回成功**。`draft` 那条形状更坏：`src/draft.rs` 的 `write_or_update_article_file` 在草稿已存在时动作是 `Updated`，覆盖掉的是用户写到一半的稿子。另一条同时暴露：我在本轮文档里写了「这条通道没有接缝可注入」，而 `crate::ai::set_test_ai_response` 从上一轮就存在，还被三个测试用着。（那批变异测试结果随后作废：cargo-mutants 逐个变异体重新拷贝工作树，而我在它跑的中途改了 `src/ai.rs`，结论必须等树定型后重跑。）

**根因：** 四层。

1. 判据只挂在「平台状态字段」上（`finish_reason`），没挂在「正文本身」。平台可以同时说「我讲完了」和一个字都不给——完整性有两个维度，我只守了一个。
2. 落盘点没数全就给判据选好了层级。我写下「`write_article_content` 是四条命令共用的唯一落盘点」之前没有 grep 过落盘函数名——实际是六个调用点对应三个落盘函数（`write_article_content` 服务 polish / expand / ship --ai / photo-vision，`write` 与 `draft` 走 `src/draft.rs`），而 `expand_article` 会先把正文包进 frontmatter（`expanded_article_output`），空串到它的落盘参数里已经不为空。判据挂在这一个函数上，等于假设「以后新增的落盘路径也会记得走它」。
3. 「没有测试跑到这一行」是事实，「这条通道没有接缝」是对系统结构的断言。我写下后者时 **没有 grep 过那个能力名**，而它一次 grep 就能推翻——错误口径随后被我复制进四份文档。

**修复：** 三层，主保证放在通道出口。① `parse_chat_response`：`finish_reason` 说「完整」但正文 `trim()` 为空 → `ai_request_failed`（不新增错误码：「答了但答的是空」与「平台拒了」的处置完全一样），报错带 `finish_reason` 原值与「nothing was written」；② `ai::finish_model_output`——`call_ai` / `call_ai_with_images` 的**唯一出口**（清洗之后、返回调用方之前）再判一次，六个调用点、三个落盘函数从此都拿不到空正文，测试接缝也走这里；③ `ai_workflow::write_article_content` 落盘前留第二道闸，并给它一条**直连**测试。端到端补两条：`polish_article` 全链与 `draft_from_inbox` 覆盖已有草稿那条，都断言返回失败且原文逐字未变。第三件事是改文档：把「没有接缝」改成「接缝在 `call_ai` 入口、绕过 `send_ai_request`」。

**防复发：** ① 看到「整个函数体被换成常量返回」的存活，先问「这个形状在真实世界对应什么」——对应的是数据损坏，它就是**产品缺陷**，不能当「单测不可达」写进 `exclude_re` 换绿灯；本轮那两个变异体到最后仍然不可达（没有测试能进到 `send_ai_request`），但它们把一个能修的 bug 交到了手上。② 文档里写「没有接缝 / 不可能 / 从未」这类关于**结构**的断言前，必须先 grep 那个能力名；同一句话写了四份本身就是风险——红线只有一个真源，其余只留索引。③ 给一条判据选层级之前先把消费点数全（本轮是 `grep -rn 'fs::write' src/ai_workflow.rs src/draft.rs`）：把不变量挂在「恰好先想到的那个函数」上，它保护的范围就等于我当时的猜测，而不是代码的实际形状。放在**出口**上通常比放在**某个消费点**上更结实，因为出口数量是可数的，消费点会新增。④ **遍历式断言挡不住整函数常量替换**：`assert!(!code.summary().is_empty())` 与 `assert_eq!(entry["summary"], code.summary())` 两侧取的是同一个函数，把它换成任意非空常量两者照样绿；先按 `code.lesson().is_some()` 过滤再去核内容的守卫更糟——删掉一个分支等于把那个码从自己的射程里摘出去，过滤条件本身替被删的代码作了证。对外印出的文案必须逐码写死期望锚点，锚「这条码独有的处置方向」，不抄整句（抄全句等于让人不敢改文案）。⑤ **真要 exclude，先用计数核生效范围**：`--list --no-config` 列全量、加上 exclude 再列，差值必须等于预期排除数，还要确认那个函数名下没有别的算子被连带排掉（本轮 `src/ai.rs` 先 160 → 158 排掉 `send_ai_request` 那 2 条，补上 10 条第三类 Timeout 后是 160 → 148）；注释里必须写明「不是等价变异」和失效条件，否则排除就变成永久性的沉默。⑥ **注释承诺的行为必须有测试喂那个形状**：`next_reasoning_tag` 的注释说「后面只跟空白或 `>`」，但既有测试全用紧贴 `>` 的写法，于是「`<=` 越界读」和「根本不跳空白」两类故障都能存活。写注释就是在立契约，契约的另一半是至少一条把那个宽松形状喂进去的测试；否则注释只是给下一个人的安慰。⑦ **Timeout 不许按函数名放宽排除**：同一族算子里常常混着「真被抓住的」——本轮 `next_reasoning_tag` 的 8 条 `+=` 里，`658:20` 与 `666:19` 的 `-=` 是下标退到 0 后循环正常退出、测试当场变红的，写成 `in next_reasoning_tag` 就把这两个真缺口一起盖掉。第三类排除只能逐条钉 `文件:行:列:替换值`，并用 `--list` 的差值等于预期条数、且**留下哪些同族算子仍在列表里**两侧同时核。

**证据：** 第一批三处注入各自回验。① 把 `parse_chat_response` 的判据改成 `if false &&` → `an_empty_reply_is_not_permission_to_blank_the_file` 与 `a_whitespace_only_reply_counts_as_empty` 当场红。② 把通道出口 `finish_model_output` 的判据关掉 → `the_ai_channel_never_hands_back_a_blank_reply` 与 `a_blank_ai_reply_never_blanks_an_existing_draft` 红，而 `a_blank_ai_reply_never_blanks_the_article_file` 仍绿（落盘那层还拦得住）。③ 把 `write_article_content` 的闸改成 `if false &&` → 只有直连那条 `the_write_gate_refuses_blank_content_without_touching_the_file` 红——② 已在时端到端不再拿得到空串，而上一轮 ② 还不存在时、单独关 ③ 的注入拿到的是 `Ok("polished\n  /var/folders/…/note.md")`，即「已清空白盘 + 宣称成功」，原始缺陷现场复现。④ 第二批存活四个注入各自回验：`summary` 与 `first_check` 同时换成 `"xyzzy"` → 45 条相关测试里只有 `the_ai_codes_keep_their_own_diagnosis_direction` 红；单独删 `lesson()` 里 `Self::AiRequestFailed` 那一支 → 46 条里同样只有这条红，`every_lesson_reference_points_at_a_real_heading` 仍绿（自我摘除由此得证）；`ai_status` 函数体开头塞常量返回 → 新增两条 doctor 测试红；只把 `doctor_report` 的 `config_status == "found"` 改成 `!=` → 只有 `doctor_ai_status_follows_the_loaded_config` 红，它输出的正是那句谎报「deepseek + deepseek-chat (missing DEEPSEEK_API_KEY)」，而 `doctor_json` / `doctor_text` 那几条全绿。`grep -rn "set_test_ai_response" src/` → 命中定义与三处调用。逐文件覆盖率与全量测试数以 `writing/operations/2026-12-14-*.md` 为准（绑被测树）。⑤ 树定型后重跑整轮（diff base 换成提交 `2e3f6f4`，变异体 57 → 138）又抓到 **4 条 MISSED，全在 `src/ai.rs::next_reasoning_tag`**（`657:22 <→<=`、`665:21 <→>` / `==` / `<=`）：函数头上的注释写着「标签名必须整名匹配且后面只跟空白或 `>`」，而当时 10 条 `model_output_*` 测试喂的全是紧贴 `>` 的写法——`grep -c "fn model_output_" src/ai.rs` 现在 12。补 `model_output_survives_a_tag_name_that_runs_off_the_end`（标签名撞末尾、空白撞末尾）与 `model_output_strips_tags_with_spaces_before_the_bracket`（`<think >` 这种带空格的括号）后，四个注入逐个回验，每轮都先确认输出里有 `Compiling moonpub`（没有重编译的红和绿都不算结论）。第一轮那 57 个的 diff 是在并行提交 `94de9f9` 之前截的，那笔提交把本批一部分 `src/ai.rs` 扫进 HEAD，旧 diff 就选不到那些行——`Found 138 mutants to test` 这种数字看着完全正常，同处顺手核了 `-U0` 这个已知坑：第二/三轮的 diff 没加 `-U0`，比第一轮多带 42 行上下文，本可以凭空放大变异体集合；`cargo mutants --list --in-diff` 对两份 diff 双向比对得 **138 = 138、setdiff 为空**，这一轮的上下文行没引入新变异体，涨幅全部来自换基线。结论：差集要自己算，不能因为数字看起来合理就当口径一致。同轮另有 **10 条 Timeout** 也在这两个函数上（`+=`→`*=` / `-=`，与 `next_reasoning_close_tag` 的 `Some((0, 0))` / `Some((1, 0))`），逐条按 `mutants.out/outcomes.json` 的 `log_path` 打开复核：10 份日志都有 `Compiling moonpub`，其中 `646:15` 的 `-=` 还带 16 个 `FAILED`——判据抓住了它，只是同一次运行里另有测试陷入死循环，整条才被记成 Timeout。它们既不等价也不可达，是**变异后永不返回**（下标原地不动 / 在 0 与 1 之间来回跳 / `pos = close_end` 恒为 0），已逐条按 `文件:行:列:替换值` 登记进 `.cargo/mutants.toml`。计数差核生效：`--list --no-config --in-diff` 140 → 加排除 128，`next_reasoning` 名下 45 → 35。

### 本地 mock 服务端「写完就关」是随机 flake：close 时接收队列里还有未读字节

**现象：** `bili::client::tests::write_requests_are_never_retried_on_a_risk_code` 在同一棵树、同一 shell 里十次挂一次，报错两种：`ureq` 侧 `failed to read exact buffer length from stream: Os { code: 22, kind: InvalidInput }`，或 `expect("HTTP 200 就该回 body")` 直接失败。这条测试是登记在册的守卫（`invariants.toml` id=23），十次挂一次就等于 CI 随机红。

**根因：** 三个 mock 辅助（`mock` / `mock_recording` / `mock_counting`）都是「单次 `read` 4096 字节 → `write_all` 响应 → 丢句柄关连接」。单次 `read` 往往只拿到请求头，正文还堆在服务端接收队列里；带着未读数据 `close` 会让内核发 RST，客户端随后的读直接失败（macOS 上是 `EINVAL`）。与被测代码无关——它是测试自己的 TCP 行为。

**修复：** 抽一个 `respond(stream, body)`：写完响应 → `flush` → `shutdown(Write)` → 设 500ms 读超时后**读到 EOF 或超时为止**，保证 `close` 时接收队列是空的；三个 mock 全部改用它。

**防复发：** 本地 mock HTTP 服务端不能「写完就关」。判据很简单：关连接前把对方发来的字节读完（或者干脆不关、等到客户端先关）。凡是「同一个测试偶尔挂、报错在 ureq / 客户端读流里」的，先怀疑 mock 的连接生命周期，而不是去给被测逻辑加 `sleep`。

**证据：** 2026-12-13：修前混合工作区树 9/10 通过、在 `git worktree add --detach target/_wt-head HEAD`（提交 `db005fe`）的干净树上同样 9/10——证明与本轮改动无关；修后单测 20/20，全量 `cargo nextest run --all-features` 连跑两遍均 1715 passed / 1 skipped。

### B 站图文动态明明发出去了，默认明细接口却让我以为「正文丢了」

**现象：** `moonpub bili images --execute` 首次真发成功（`dynamic id: 1281149926547390466`），我拿 `x/polymer/web-dynamic/v1/detail?id=...` 回读核对，看到 `modules.module_dynamic.desc` 是 `null`、`major.opus` 也是 `null`，整份响应里搜不到我们发的那句文案——看上去「只建了图、文字被 B 站静默丢弃」，差点去改 `create/dyn` 的 `contents[]` 形状（而那个形状和一手文档示例逐字一致）。

**根因：** 回读用的默认 feature 集不包含 `itemOpusStyle`。不带它时，带图的动态在明细接口里 `desc` 恒为 `null`、文字整个不返回；带上 `features=itemOpusStyle` 后同一条动态变成 `MAJOR_TYPE_OPUS`，文案在 `major.opus.summary.text` 里逐字可读。同一账号空间里另外 11 条图文动态用默认接口回读**也全是 `desc: null`**，说明这不是这条动态的问题，而是读法的问题。写入是对的，错的是我选的验证口径。

**修复：** 代码没改（发出去的本来就是对的）。验证口径改成两条同时成立才算「发出去了」：带 `features=itemOpusStyle` 的明细接口回读（核 `visible` / 作者 mid / `opus.summary.text` 原文 / 图片张数与尺寸），或 `www.bilibili.com/opus/<id>` 页面 HTML 里能搜到那句文案。默认明细接口的 `desc: null` **不能**当正文丢失的证据。

**防复发：** 核验「写进去了没有」时，读接口必须和写接口同代——很多平台把新旧两套返回形状放在同一个端点的 feature 开关后面。回读要核到**内容原文**（文案、张数、尺寸、作者 mid），只核 `code: 0` 或 `id` 存在都证明不了内容对；而「字段是 null」在没排除 feature 开关之前，同样证明不了内容错。

**证据：** 2026-12-13 真机：默认 `.../v1/detail?id=1281149926547390466` → `code: 0`、`desc: null`、全文无文案；同 id 加 `&features=itemOpusStyle,opusBigVideo,decorationCard` → `MAJOR_TYPE_OPUS`、`opus.summary.text` = 「MoonPub 第一次在 B 站发图文动态（试水）」、`visible: true`、作者 寻月隐君 `mid=408226866`、`opus.pics` 1 张 900×500 / 203.553 KB / `i0.hdslb.com`；`https://www.bilibili.com/opus/<id>`（带登录 Cookie + 浏览器 UA）页面含同一句文案、title「寻月隐君的动态 - 哔哩哔哩」；`feed/space?host_mid=408226866` 的 12 条图文动态默认接口全为 `desc: null`。

### 凭据不该让人手工抠：`bili login` 落地，以及「坏的环境变量绝不静默换账号」

**现象：** B 站链路只认 `BILI_COOKIE`，于是取凭据变成了「打开 DevTools → 复制整条 Cookie 头 → 贴进 `.env`」。我一度把它当成方案，用户直接否决：「不对 不应该人工的」。同一段时间 `.env` 里的 `BILI_COOKIE` 先后是模板占位符、缺 `SESSDATA` 的 55 字符垃圾值，命令每次都诚实地失败在解析层。

**根因：** 微信（`moonpub login`）和小红书（独立 profile）都是扫码登录，B 站却只有环境变量一条路——这是能力缺口，不是配置问题。补 `bili login` 时又撞上两个判据缺陷：① cookie 域判据写成 `domain.contains("bilibili.com")`，`bilibili.com.evil.example` 会被当成 B 站域（测试当场抓红）；② 环境变量优先于登录态的直觉写法，在「环境变量设了但解析不了」时会把刚扫码存下的好登录态堵死，或者更糟——静默换用另一个账号。

**修复：** 新增 `src/bili/login.rs`：CDP 拉起**独立** profile（`~/.config/moonpub/bili-chrome-profile`）让人扫码，拿到能拼出 `SESSDATA` + `bili_jct` + `DedeUserID` 的 cookie 才算成功（不看 URL、不看页面文案），存 `~/.config/moonpub/bili-session.json` 并 `chmod 600`；域判据改成域边界匹配（`== "bilibili.com"` 或 `ends_with(".bilibili.com")`）。凭据来源选择抽成纯函数 `auth::pick(env_raw, session_header)`：环境变量优先、没设或空白才回落登录态、**设了但解析不了就报错并同时说清「有一份登录态但不会自动换用」**。`Risk` 加第四档 `Session`（不要求已有登录态、不改平台状态、文案必须写明会开浏览器）。`whoami` 多印一行 `source:`。

**防复发：** ① 取凭据是产品能力，不是文档里的一句「请自行获取」；能扫码就不要人抠 DevTools。② cookie / token 的域判据一律按域边界匹配，`contains` 迟早会漏一个 `xxx.com.evil.example`。③ 多个凭据来源并存时，「坏的那个」不能被静默跳过——写命令会把内容发到平台上，用一个操作者没选的账号发出去，比直接失败坏得多。④ 凭据落盘必须收紧权限（0600），`set_permissions` 失败也算失败。

**证据：** 2026-12-13：`moonpub bili login` → `logged in as mid=408226866; saved 27 B 站 cookies to ~/.config/moonpub/bili-session.json`（实测 `mode=600 size=9105`）；`moonpub bili whoami` → `source: saved session …` + `logged in: true`；紧接着 `bili images --execute` 首次真发成功。测试：`bili::login::tests::only_bilibili_domains_are_bilibili` 在 `contains` 版本下红、改域边界后绿；`bili::auth::tests::a_broken_env_var_never_silently_switches_accounts` / `env_var_wins_over_the_saved_session` / `the_saved_session_is_used_when_the_env_var_is_absent_or_blank` / `no_credential_anywhere_names_the_env_var` 覆盖四条分支；`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 干净；`cargo nextest run --all-features` → 1715 passed / 1 skipped（含其他会话未提交改动的混合工作区树；本轮新增 10 条测试）。

### 不带 UA 的状态码会骗人：我差点把 B 站动态链接改错

**现象：** `image_post::render_posted` 拼的是 `https://t.bilibili.com/{dyn_id}`，注释写着「未在真机验证过」。想用公开只读消掉这个未知，就拿文档示例里的真实 id 直接 `curl -I`，结果 `t.bilibili.com` 回 404、`www.bilibili.com/opus/<id>` 回 200——看上去该把 URL 换成 opus。

**根因：** B 站按 User-Agent 反爬，curl 默认 UA 会被当脚本，两个路径的状态码一起翻面。带上浏览器 UA 重测，结论正好反过来：`t.bilibili.com/<id>` 回 200、标题「动态-哔哩哔哩」；`www.bilibili.com/opus/<id>` 回 404、标题「出错啦! - bilibili.com」。第一轮那个「该换形状」的结论，完全是 UA 造出来的。

**修复：** 没改 URL——它本来就是对的。只把注释改准：形状已实测（带 UA 回 200），并写清实测暴露的局限：这条路径回的是前端壳页面（3873 字节）、**不校验 id 是否存在**，因此它证明不了动态真的建出来了；判断发没发出去只能拿 dynamic id 去 App / 网页打开。

**防复发：** 判断外部站点可用性时，退出码和状态码都不够——必须带浏览器 UA，并看一眼响应内容（title / 正文），两条都满足才算结论。已有那条「子进程 curl 退出码为零不代表请求成功」要往上再补一层：连状态码也会因 UA 翻转。

**证据：** 2026-12-13：无 UA 的 `curl -I https://t.bilibili.com/755402172521250838` → 404、`.../opus/...` → 200；带 Chrome UA 的 `curl -L -o file -w '%{http_code}'` → `t` 200 / 3873 字节 / title「动态-哔哩哔哩」，`opus` 404 / 5671 字节 / title「出错啦! - bilibili.com」。测试用的 id 取自 `pskdje/bilibili-API-collect` 的 `docs/dynamic/publish.md` 响应示例。

### 草稿 JSON 的 `articles[0]` 会 panic：越界索引必须先校验

**现象：** `moonpub update-draft` 在 `<slug>.draft.json` 被手改、被截断或来自旧版本（`{"articles":[]}` / 缺 `articles` / `articles` 不是数组）时直接 panic（`cannot access index 0 of JSON array of length 0`），而且是在换完 access_token 之后才崩；cookie 通道的建草稿在 `build_create_draft_form` 里同样崩。测试 `push::tests::pipeline::update_draft_allows_fresh_html_past_the_gate` 也因此在导出过 `WECHAT_APPID` / `WECHAT_SECRET` 的 shell 里全量红——它原本靠「没有凭据 → 早退」结束，有凭据就真去换 token 再撞空数组。

**根因：** `serde_json` 的 `Index` / `IndexMut` 对越界索引不是返回 `None`，是 panic；`v["articles"][0]` 这种写法把「文件内容不可信」当成了「结构一定对」。第二层根因是测试没有隔离凭据：命令在门禁之后才解析凭据，测试却让它读进程环境。

**修复：** 两处都改成 `get("articles")` → `as_array` → `first`（`update_draft` 用 `get_mut` / `as_array_mut` / `first_mut` + `Value::take`），取不到就返回 `AppError::PushFailed`（`draft json has no articles`），不 panic、不发请求。测试侧把 `update_draft` 拆成 `update_draft_with_client`，注入**构造 client 的闭包**而不是建好的 client——凭据解析必须留在产物门禁之后，否则「产物旧」会晚于缺凭据报错；测试注入 `MockWechat`，门禁本身另用一次直接调用钉住。

**防复发：** 任何从磁盘 / 网络读来的 JSON 取下标前先确认它是数组且非空；命令的凭据解析与网络调用要能在测试里被替换掉，不允许单测读进程环境里的真实凭据（换 token 会让用户正在用的 token 失效）。跑全量测试的结论要写明 shell 环境。

**证据：** 2026-12-13：`cargo nextest run --all-features` 在导出 `WECHAT_APPID` / `WECHAT_SECRET` 的 shell 里 **1549 passed / 1 skipped**（本提交；修复前父提交 `ad41538` 在同一 shell 里因上述 panic 全量红；含另一会话未提交代码的主工作区为 1653 passed / 1 skipped）；`RUST_BACKTRACE=1` 的栈把 panic 定位到 `src/wechat.rs` 的 `update_draft`；新增 `wechat::tests::update_draft_rejects_draft_json_without_articles` 与 `push_browser::tests::create_draft_form_rejects_draft_json_without_articles` 覆盖空数组 / 缺字段 / 非数组三种输入。

### 二手摘要会换掉因果链：一手 README 才是依据

**现象：** 为 B 站写链路找风控依据时，检索到聚合站（glama.ai / lobehub）的摘要写着「B 站 2026-11 起，**未签名**的纯表单请求即使返回 `state=0`，评论也会被标记为仅自己可见（`state=17`，匿名读取 12006）；签名后恢复公开」。如果采信，会直接推出「写请求必须带 wbi 签名」这条红线。

**根因：** 摘要不是压缩，是改写。去读一手 README（`nuko777/bilibili-mcp`）原文，写的是「视频评论的 `Referer` 必须是视频页 URL；用默认首页会被判为低信任请求并进入 `state=17`」——成因是 Referer，不是签名。两条结论方向完全不同：一条要你加签名，一条要你改 Referer，共同点只是都提到了 `state=17`。把摘要当依据，等于给自己造了一条不存在的要求。

**修复：** 聚合站摘要只用来找线索，结论必须回到一手源码 / 文档。据此实现的 Referer 推导在注释里写明依据等级：视频页 Referer 有一手依据（但只覆盖评论，详情接口无证据）；member 域 Referer 是按真实浏览器行为推的、**无一手依据且写链路未验证**；upos 沿用现状，因为 biliup 在 upos 上根本不设 Referer——没有依据就不发明一个值。

**防复发：** 写进红线的一条：依据等级必须写在注释里，别把推理当结论。判断口径是「这句话的出处能不能打开看到原句」——打不开的摘要只能当检索线索，不能当设计依据。

**证据：** 2026-12-12：聚合站摘要 vs `raw.githubusercontent.com/nuko777/bilibili-mcp/main/README.md` 原文逐句对照；另读 biliup 的 `client.rs` / `uploader/bilibili.rs` / `uploader/line/upos.rs` 一手核实「整条 web 投稿链路不设 Referer、buvid 是本地随机生成的假值」。

### 可选加固不能变成新故障点：软失败还得带静默期

**现象：** 给公开只读加上风控指纹（`buvid3` / `buvid4`，取自 `x/frontend/finger/spi`）之后，新写的「指纹拿不到也该成功」测试红了：少给一个 `spi` 路由时，每个后续请求都会再打一次 `spi`。

**根因：** 第一版只缓存成功、失败直接返回 `None`。而指纹是**加固不是必需品**（不带指纹的只读请求实测能跑通，biliup 甚至本地随机生成假 buvid 就能投稿），所以拿不到时选了软失败——但「软失败」只解决了「不会挂」，没解决「每个请求都多发一次注定失败的请求」。一个可选优化就此变成请求量翻倍，还多了一个新的失败点。

**修复：** 缓存位连失败时间一起记：成功静默 1 小时、失败静默 60 秒；`-352` / `-403` 作废缓存（连同失败静默期）后重试一次。测试断言「`spi` 只被调用一次」而不是断言成功——后者在请求量翻倍时照样绿，是个假绿。

**防复发：** 任何「拿不到就用默认值」的软失败都要问一句：下一个请求会不会再试一次？同类场景：可选元数据、可选配置、可选重试。另有一条独立红线：只读 GET 才可以重试，**写通道一个重试都不许**——重发 `add/v3` 可能多投一篇稿。

**证据：** 2026-12-12 `src/bili/client.rs`：`fingerprint_failure_is_soft_and_not_retried_on_every_request`（断言 `spi` 调用次数 == 1）与 `write_requests_are_never_retried_on_a_risk_code`（计数 mock 断言额外请求 == 0）；真实接口复验 `bili popular` / `bili view` 正常，每次运行 `spi` 只取一次。

### 「字段没有」有两种写法：空串和缺失不是一回事

**现象：** `moonpub bili search 读书` 在真实接口上跑通后，20 条结果里有 3 条的 bvid 那一列是空白，看起来像渲染坏了。同一页其它 17 条都正常，代码里也明明写了「没有 bvid 就打 `(no bvid)`」的兜底。

**根因：** B 站把课堂结果（`type: "ketang"`）混进了 `search_type=video`：这些条目有标题、作者、播放数，但 `bvid` 是**空串**而不是字段缺失。读取函数只判「字段在不在」，于是拿到 `Some("")`，`unwrap_or_else` 的兜底根本不触发，输出里就是一段空白。也就是说，「外部接口说没有」至少有三种写法——字段缺失、`null`、空串——而兜底只盖住了前两种。

**修复：** `text()` 一次性把空串 / 纯空白当缺失；搜索渲染对没有 bvid 的条目打出类型标记（如 `[ketang]`），并在末尾写明「N 条不是视频、`bili view` 打不开」——空白列会被读成渲染坏了，而它们确实也打不开。

**防复发：** 单测 `non_video_results_are_labelled_instead_of_left_blank`（一条视频 + 一条课堂，断言类型标记与说明行都在）。通用口径：字段读取层统一收口「缺失 / null / 空串」，不要在每个渲染点各判一遍。

**证据：** 2026-12-12 真实接口 `moonpub bili search 读书 --page 1`：20 条里 3 条 `type=ketang`、`bvid=""`（同一页的 `popular` / `view` 均正常）。同一次取证还确认：未签名的直连请求被 HTTP 412 拦截，签名客户端正常返回——wbi 签名是必需的，不是可选优化。

### 新增错误码必须同时补一条能产生它的失败样本

**现象：** `src/bili/` 加了 `ErrorCode::BiliApi` 之后，全量测试红：`ErrorCode::ALL lists codes no failure can produce: ["bili_api"]`。并行会话的变异测试也因此在未变异的树上就失败、拒绝开跑。

**根因：** 注册表对账 `every_classified_code_is_in_the_registry_and_vice_versa` 是**双向**的：`classify()` 能产生的码必须在 `ALL` 里，`ALL` 里的码也必须真的能被某条失败路径产生。新增错误码时只改了 `ALL` 和 `classify()` 的 match，没往 `all_failures()` 样本里加一条，于是这条码在测试眼里是「永远不会被产生的注册项」。

**修复：** 往 `all_failures()` 补两条 `AppError::BiliApi`（业务码失败 + `v_voucher` 假成功），把两种形态都盖住。

**防复发：** 改 `ErrorCode` 时三处一起改：`ALL`（含数组长度）、`classify()` 的 match、`all_failures()` 的样本。这条测试本身就是防复发机制——漏一处会当场红，而且会连带挡住同一工作区里别人的门禁。

**复发记录（2026-12-14）：** 同一条坑在加 YouTube 车道时又踩了一次（`youtube_api` / `youtube_auth` 只登记不构造），而且仍然是在**全量** `cargo nextest run --all-features` 里才红的——局部过滤 `youtube::` 什么都看见不了，因为守卫住在 `src/protocol/error.rs` 的测试模块里。改共享注册表（`ErrorCode::ALL` / `help::COMMANDS` / `cli` 分支）必须跑全量，这不是谨慎是必需。

**证据：** `src/protocol/error.rs`；修复后全量 `cargo nextest run --all-features` 1627 passed / 1 skipped。

### 发布是不可撤销的外部副作用：没有台账就一定会重复发

**现象：** 同一天里小红书账号出现了两条《月亮、虫子和花》。代码本身没错——真机证据显示两条都发布成功、落地 `/publish/success`——错的是**命令被执行了两遍**。同一批照片、同一份文案、同一个账号，结果就是重复内容；读者看到的是「这号在刷同一篇」。

**根因：** 「这条发过没有」这个事实只存在于账号侧，本地进程里没有任何地方记得。发布是**不可撤销的外部副作用**：不像写文件会被覆盖、不像数据库有唯一约束，账号里的笔记发出去就在那里。只要命令能重跑，重复发就只是次数问题。这跟「把判据写严一点」是两类问题：判据管「这一下点中了什么」，管不了「上一次跑完留下了什么」。

**修复：** 新增 `src/xhs_ledger.rs`，台账落在 `~/.config/moonpub/xhs-publish-ledger.json`。三条规则：①**指纹去重**——标题 + 正文 + 每张图的文件名与字节数做 blake3，发过的指纹拒绝再发；改过文案或换过图指纹自然变，属于新笔记照发。字段写长度前缀，否则 `("ab","c")` 和 `("a","bc")` 会算出同一个哈希。②**滚动 24 小时配额**（默认 2 篇，`MOONPUB_XHS_DAILY_CAP` 可调、下限硬卡 1）——用滚动窗口而不是自然日，是因为本机没有时区库，硬编码 UTC+8 会在别人的机器上算错日子。③**只记 `published=true`**——判据是「未确认」时不记，否则人工核实后该补发的那一条就再也发不出去。台账在**开浏览器之前**生效，全篇被拦时命令返回非零错误而不是「成功」。

**防复发：** `property_tests::xhs_ledger_only_blocks_what_it_recorded` 钉两条性质：没记过的指纹只能因额度被拦（**拒绝必须有证据**，否则全新内容会被永久误拒）；记过一次的指纹无条件被拦（这就是「跑两遍不会重复发」的形式化说法）。两次受控变异双向验证：关掉指纹匹配 → 报「fp-0 必须被拦」；把 `recent >= cap` 放宽成 `> cap` → 报「窗口内已有 1 篇、上限 1，却放行了新内容」。拒绝提示里必须带出路（`MOONPUB_XHS_IGNORE_LEDGER=1`），写在报错现场而不是只写在文档里。台账解析失败**不能静默清空**：降级为空但打印「本次的历史去重保护失效」——悄悄失效下次一定重复发。

**证据：** 13 个单测 + 1 个性质测试（2,000 组随机台账状态）；`invariants.toml` id=15；`docs/XHS_PUBLISH_ZH.md` 的失败模式表与「未验证」表都已登记。仍未真机复验的是「第二次执行被拒」这一条——那需要一个真实发布包连跑两遍，属于下一步。

### 把照片做成文章：配文宁可少说，也不能假装知道

**现象：** 用户想把电脑里的大量照片做成「回忆录」发公众号，要求「配几句话，但要实事求是」。这类需求有个天然陷阱：最容易写的配文恰恰是编的——「那年夏天一家人去公园」听着完整，其实照片里看不出人物关系、地点和季节，AI 一写就像真的。

**根因：** 「让文章好看」和「只说能确认的事实」这两个目标会打架。没有硬约束时，生成配文会自然滑向脑补；拍摄时间也容易被文件修改时间冒充——照片一旦复制、转发、从群里存下来，mtime 就变成操作时间，和拍摄时间毫无关系。

**修复：** 新增 `src/memoir.rs` + `moonpub memoir <dir> --name <合集名>`。配文只允许三类可确认事实：拍摄年月、像素尺寸、时间来源；不写地点（离线查不准，硬写反而违背实事求是）、不写人物和情绪。时间三级兜底并如实标注来源：EXIF DateTimeOriginal → 标「拍摄时间」；无 EXIF 用文件 mtime → 标「文件时间（非拍摄时间）」；两者皆无 → 标「时间未知」排最后。HEIC 明确跳过并提示先转 jpg（微信不收、本构建跨平台不解码），不假装支持。图片复制进文章的 `assets/` 使文章自包含，源文件移动也不失效。

**防复发：** 时间来源做成 `TimeSource` 数据而非散落字符串，`caption` 是纯函数——「未知」即使意外带了年月也只输出「时间未知」。两条受控变异守这条红线：把文件时间标注改成「拍摄时间」→ 2 条测试当场红；让未知时间显示年月 → 专门守它的测试当场红。`slugify` 提升为 `slugify_shared`，intake 与 memoir 共用，避免生成路径出现两份口径。

**证据：** 真实二进制跑三张手写 EXIF 的 JPEG + 两张无 EXIF 图：2019/2023 正确读成拍摄时间，无 EXIF 的标「文件时间（非拍摄时间）」；`render` 后图片引用为相对路径、产物齐全。1288 → 1299 passed，行覆盖 86.27% → 86.28%（memoir.rs 行覆盖 89.21%），fmt / 严格 Clippy 干净。第一步止于本地生成，接草稿箱与封面等用户看过效果再定。

### 「测试通过」是一句会过期的声明，除非它绑定了产生它的源码

**现象：** 回答「现在能不能上线」时，只能翻 `PROGRESS.md` 手抄一个「1274 passed / 86.24%」，再临时重跑一遍确认。这些数字写在文档里不会过期，但代码天天在改——它们证明的是写文档那一刻的代码，不是当前代码。同样，测试数一路上涨从来没人守着「不许悄悄删测试」；删掉几个失败用例、少跑几十个测试，套件照样绿。

**根因：** 证据和它证明的对象之间没有绑定。assay-research（OmShiv/assay-research）的核心做法是把每条 claim 绑到它覆盖的源码的 Merkle 哈希上：依赖锥里任何文件一改，claim 自动 stale，不需要谁记得更新。moonpub 缺的就是这个绑定，以及「测试数不许下降」的单调性检查。

**修复：** 新增 `scripts/evidence.sh`：`record` 跑全量 nextest + coverage，把测试数、行覆盖、源码哈希（只算 `src/**/*.rs`，不含版本元数据——发版 PR 只改版本文件，不该让证据假性过期）写进 `evidence.json`；`check` 只读校验三道闸——① 当前源码哈希与证据不符即 STALE；② 测试数低于历史峰值即 FAIL，除非 `--approve-test-drop` 写明理由；③ 行覆盖低于下限（与 `coverage.sh` 同一口径，取 TOTAL 行的 Lines 列字段 10，不是 Regions 列）即 FAIL。`release-pr-check.sh` 在纯版本 PR 判定后调用 `check`，证据过期先拦住，再做 CI 检查。

**防复发：** `tests/evidence_contract.rs` 6 条测试在 sandbox 里验证三道闸真的会拦，并钉住两个易错口径——哈希只覆盖源码、覆盖率取 Lines 列。`MOONPUB_EVIDENCE_ROOT` 是测试接缝，让契约测试不碰真实证据。录制本身没有死锁：契约测试只检查结构和自洽，不强求 fresh，否则「先录制才能测试、先测试才能录制」互相卡住。

**证据：** 1288 全量测试通过，行覆盖 86.27%；三道闸各做一次受控变异——追加一行源码 → check 报 STALE 退出 1、把测试数改成 900 → 报单调性失败、把覆盖率改成 70 → 报低于下限；恢复后全部回到 FRESH。`release-pr-check.sh` 只读模式确认证据检查先过，再如实报告发版 PR 的 run 被 GitHub 扣住（`action_required`，退出 3）。借鉴范围有取舍：assay 的 append-only 签名账本和对抗式双人审查没有引入——单人 CLI 没有互不信任的多个 agent，那套协议只会增加维护面；机械门禁我们已经有，这次补的是它缺的「证据新鲜度」。

### 收尾那几行才是最危险的：`let _ =` 丢掉的状态，和记不下 id 的孤儿草稿

**现象：** 两件事，用户看到的样子完全不同，根因却是同一处。

一是 `moonpub status` 偶尔少了某篇的某一步——明明 `moonpub render` / `push` 打印了成功，状态列表里却没有 `rendered` / `ready` 那条。没有报错，所以基本没人会想到是写状态失败。

二是公众号后台里出现重复草稿：同一篇文章有两份，其中一份 moonpub 再也不管它（`delete-draft` 也不认识它）。

**根因：** 收尾阶段（草稿已经建好、正文已经渲染完）的错误没有出口。

```rust
let _ = add_status(articles_dir, &slug, "ready", &media_id);   // 四个调用点都这么写
```

状态文件写不进去（`.moonpub` 只读、磁盘满、锁文件权限不对）时，这一行什么也不说。同一段收尾里紧挨着的 `provenance::write(...)?` 失败却是硬错误——**两种态度写在相邻两行**，本身就说明没人想过状态失败该怎么办。

孤儿草稿那条更隐蔽：

```rust
let media_id = create_draft_cookie(...)?;      // 草稿此刻已经建在微信端了
fs::write(&media_id_path, &media_id)?;         // 这里失败，? 直接返回
```

`?` 返回时微信端已经有一份草稿了，而本地 `media_id` 文件的还是**上一份**的值。下一次运行 `previous_media_id` 读到旧号 → 建一份新的 → 删掉旧的 → 而刚才那份 `?` 掉下来的从来没人知道它存在。每失败一次，后台多一份永久残留。

**修复：** 两条都改成「失败必须有出口，但不必都是硬错误」。

1. `status::add_status_note(...)` 返回一行可拼接的提示（成功为空串），四个调用点把结果拼进输出，形如「⚠ 状态未记录（…）——moonpub status 不会显示 a 的这一步」。推送本身是成功的，不该因为记状态失败而失败；但也不能一声不吭。
2. `push_browser::persist_media_id(path, slug, media_id, rollback)`：写不进去就调 `rollback(media_id)` 把刚建的草稿删掉，再报错。回滚失败时错误消息里带上 media_id 并提示手动删除——**「消息里必须带 media_id」是不变式**，这个号本地没留下来，它是用户唯一的补救线索。

**防复发约束：** 凡是「远端已经产生副作用、本地才记账」的顺序，都必须想清楚记账失败时怎么撤销。这条比「加个 `?`」难，但漏掉就是永久残留。同理，收尾阶段的 `let _ =` 要先问一句「失败了对用户意味着什么」，答不上来就别吞。

**证据：** 新增 6 条测试。`persist_media_id` 抽成接缝后可以断言两个行为：成功时**不**调回滚、失败时回滚拿到的正是这次新建的 id（注入的闭包直接捕获参数）。受控变异三次全部当场红：写失败当成功返回（`expect_err` 直接失败）、回滚传成 `slug` 而不是 `media_id`（`Some("a")` vs `Some("1234567")`）、`add_status_note` 失败返回空串。

### `save_session` 返回 `()`，于是「登录成功」可以是一句谎话

**现象：** 用户按提示扫码、终端打印「✅ 登录成功」，下一次 `moonpub push` 却报「session.json 中无 weixin.qq.com 的 cookie」，只能再扫一次码——而再扫一次仍然「成功」，循环往复。另有一种更隐蔽的表现：本来能用的登录态，跑一次 `moonpub login` 之后就没了。

**根因：** `cdp::save_session` 的签名是 `async fn save_session(...)`，返回 `()`。三条失败路径都被吃掉：

```rust
let Ok(cookies) = browser.get_cookies().await else {
    return;                                    // 读 cookie 失败：静默，一个字都不打印
};
let wx: Vec<&Cookie> = /* 筛 weixin.qq.com */;
if let Ok(json) = serde_json::to_string_pretty(&wx) {
    std::fs::write(path, &json).ok();          // 写盘失败：.ok() 吞掉
    println!("  [session: {} cookies saved]", wx.len());   // 无条件宣称成功
}
```

- `get_cookies()` 失败 → 直接 `return`，调用方接着打印「✅ 登录成功」。
- `~/.config/moonpub` 只读 / 磁盘满 → `fs::write` 的错误被 `.ok()` 吃掉，仍打印「N cookies saved」。
- `wx` 为空（微信换了后台域名、cookie 还没 flush）→ 把 `[]` 写进 session.json，**覆盖掉上一次可用的登录态**。而终端上「登录成功」和「0 cookies saved」同时出现，没人会注意到矛盾。

三者是同一个根因：**一个不可能失败、也无从汇报的函数，在替自己不能担保的事情宣称成功。** 上游两处调用（`setup_editor_for_draft` 与 `publish::login`）只能信任它，于是错误被推到下一个命令才以完全不相干的形式出现。

**修复：** 返回值先改成枚举，让调用方**没法**无条件宣布成功：

```rust
pub(crate) enum SessionSave {
    Saved(usize),
    SkippedTemporaryProfile,
    SkippedEmpty,        // 浏览器没给出任何微信 cookie：不覆盖已有文件
    Failed(String),
}

impl SessionSave {
    pub(crate) fn warning(&self) -> Option<String> { /* 存下了就 None */ }
}
```

配套四点：

1. 把「要不要写」从 IO 里剥出来，抽成 `persist_session(path, Option<SessionPayload>)`：`None` 时**一个字节都不动**。空列表因此构造上不可能覆盖可用文件。
2. 序列化只认微信域（复用 `wechat::is_wechat_domain`），条数与内容一起放进 `SessionPayload`，避免「报 3 条、写 1 条」这类第二次漂移。
3. 调用方按语境处理：`setup_editor_for_draft` 里登录本身已成功（页面已到 home），所以只打 `⚠` 说明「下次还得扫码」、不中止本次运行。
4. `publish::login` 的唯一目的就是落盘，落盘失败直接 `Err`，退出非零——否则用户会拿着一个假的「已登录」去推送。

**防复发约束：** `SessionSave::warning()` 返回 `None` 的语义被固定为「下次不用再扫码」。临时 profile 也属于这一类，所以它不该告警；`SkippedEmpty` / `Failed` 必须告警。任何新增的落盘结果都得落进这个二分。

**证据：** 新增 5 条测试，其中 `persist_session_leaves_the_previous_file_untouched_when_there_is_nothing_to_save` 是真回归测试（先写 `PREVIOUS-GOOD-SESSION` 再喂空列表，断言文件原样）。三次受控变异全部当场变红：空列表照写 `[]`（`Saved(0)` vs `SkippedEmpty`）、域名过滤放开成 `|_| true`（3 条 cookie 全算登录态）、`warning()` 恒返回 `None`。

### `ureq` 的读超时默认是 `None`，五处「顺手建个 agent」都是永久挂起的路

**现象：** `moonpub push` 偶尔会停在一个没有任何进度、也没有任何报错的位置，用户只能 `Ctrl-C`，而中断后草稿停在半成品状态。本地跑、对 mock 跑、网络正常时都复现不了。

**根因：** `ureq` 2.x 的 `AgentBuilder::new()` 只给 `timeout_connect` 一个 30 秒默认值，`timeout_read` / `timeout_write` 都是 `None`——文档原话是「requests may block forever on reads by default」。所以只要服务端「收下请求却不回包」（代理黑洞、CDN 挂住、对端半死），调用就无限等待。收口前仓里有五处各写各的 agent：微信 API 的 `agent_for_url`（有代理、无超时）、控制台 cookie 通道的 `AgentBuilder::new().build()`（既无代理也无超时）、`render.rs` / `ship.rs` 的封面下载与 `ai.rs` 的文本调用直接用全局 `ureq::get` / `ureq::post`（同样无读超时），`ai.rs` 还各抄了一遍「建 builder + 加 proxy」的六行。

**为什么它藏得住：** 这类缺陷的触发条件不是「代码改错了」，而是「世界不配合」。单元测试、mock 服务器、本机网络全都正常返回，唯一会暴露它的是对端静默——而这恰好是最难复现的场景。同一类问题在上一轮也出现过（图片上传的后缀与字节不符），共同点是**约束写在五处、没有任何机制要求它们一致**。

**修复：** 新建 `src/http_client.rs`，只放两件策略：

```rust
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const IO_TIMEOUT: Duration = Duration::from_secs(30); // 单次 socket 读/写
pub(crate) fn agent_for(url: &str) -> Result<ureq::Agent, AppError>
pub(crate) fn agent_for_with(url: &str, timeouts: Timeouts) -> Result<ureq::Agent, AppError>
```

用「每次读写」而不是「整个请求」是刻意的：一张 1 MB 的图在慢速上行下总时长可以超过一分钟，套整体超时会误杀正常上传；而任何**一次**读都不该卡住 30 秒。`proxy_url_for`（含 `is_loopback_url` 与 `MOONPUB_DEBUG_PROXY` 脱敏日志）从 `wechat.rs` 迁入，代理串写错**硬失败**——静默退回直连会让配了 IP 白名单的账号悄悄换一个出口，表现成「刚登录过却鉴权失败」，比报错难查得多。AI 路径保留原有整体上限，只把读超时放宽到 120 秒（模型可能憋一两分钟才吐第一个字节）。

**一处刻意的不一致：** 控制台 cookie 通道此前是纯直连，本轮**没有**把它接上代理策略，而是给了 `agent_direct(timeouts)`——签名里连 url 都没有，构造上就不可能查代理。理由是两个方向的代价不对称：「代理环境变量还在、代理进程已经退出」是很常见的状态，把一条正在工作的发布路径改走代理，会让它从可用变成连不上；而它需要的只是超时。要改出口得单独评估回退语义，不能夹在补超时的提交里顺手做。

**防复发：** 光有实现不算收口，得有机制拦住下一处裸构造。

- `tests/http_policy.rs` 扫源码：`src/` 里除 `http_client.rs` 外不许出现 `AgentBuilder::new(` / `ureq::get(` / `ureq::post(` / `ureq::agent(` / `ureq::Proxy::new(`。只扫**带括号的代码形状**，不扫裸的 `ureq` 三个字母——后者在注释与文档串里到处都是，扫它只会逼人写绕口令。
- 同一文件里有扫描器自检：文件数下界、工厂里确实有构造调用、至少 4 个模块在用工厂、喂一条样本必须报出违规。少了这些，路径写错或工厂改名都会让规则恒绿。
- `tests/module_boundaries.rs` 新增一条：`http_client` 不许反向依赖任何业务客户端——它现在被微信 API、控制台、封面下载、AI 四层依赖，一旦反向就是环。

**证据：** `src/http_client.rs`；测试 7 条，关键是 `a_stalled_server_trips_the_read_timeout`——真的起一个「收下请求却不回包」的 TCP 服务端，断言读超时在 3 秒内触发（而不是断言常量）。三次受控变异全部当场红：读超时写死 30 秒（测试等到 30.1 s 才失败，正是原始缺陷的时长）、`IO_TIMEOUT` 放大到 600 秒、`ship.rs` 退回裸 `ureq::get`（闸门指名报出 `src/ship.rs:343`）。全量 1244 → **1249 passed**，行覆盖 86.04% → **86.09%**，`http_client.rs` 行覆盖 89.93%。

### `url.contains("x.com")` 把 netflix.com 当成 Twitter，判来源必须比 host

**现象：** `moonpub fetch` 用 `url.contains("x.com") || url.contains("twitter.com")` 判是不是 X/Twitter，用 `url.contains("mp.weixin.qq.com")` 判是不是微信文章。前者会把 `netflix.com`、`dropbox.com`、`box.com` 一起说成 Twitter/X 并套上「需要浏览器执行 JavaScript」的错误文案；后者会把 `https://mp.weixin.qq.com.evil.com/s/x` 当微信文章交给 Chrome，然后由 `parse_wechat` 报一句说不清的「未找到文章正文」。

**根因：** 又一次「同一不变量两处实现」，而且和上一轮 cookie 侧是**同一种错**：按子串判域。域名的正确判据是标签边界——等于它本身，或是以 `.它` 结尾；子串匹配天然会把 `netfl` + `ix.com` 粘成一次命中。

**修复：** 新增底座模块 `src/url_util.rs`（纳入 `tests/module_boundaries.rs` 的 `LEAVES`，禁止反向依赖业务模块），只有两个函数：`host_of(url)` 用 `url` crate 取 host（吃掉 scheme / userinfo / 端口 / 大小写 / 末尾点），`domain_is_or_subdomain_of(host, domain)` 做标签边界比对。`wechat::is_wechat_domain` 改成委托后者，`fetch` 的判定改成「先取 host 再分类」，并把分类从抓取里拆出来：

```rust
fn classify_url(url: &str) -> SourceKind { WeChat | Twitter | Unsupported }
```

分类是纯逻辑、可测；`fetch_wechat` 要真 Chrome，测不了。混在一个函数里就只能靠「跑一次真命令」验证。

**一个必须处理的输入形态：** 用户会敲不带 scheme 的 `mp.weixin.qq.com/s/x`，直接交给 `Url::parse` 会失败并回落成「unsupported URL」——那是把可用输入拒掉。但「缺 scheme 就补 `https://`」又会让 `mailto:a@b.com` 变成 `https://mailto:a@b.com`，`url` 把 `mailto:a` 当 userinfo、`b.com` 当 host，凭空造出一个域（测试第一次跑就抓到了）。判据：`:` 前是合法 scheme 形状、且 `:` 后不是端口数字，才算非分层 scheme。

**防复发：** `classify_url_matches_hosts_not_substrings` 用 13 个输入钉住分类（含 `netflix.com`、`dropbox.com`、`mp.weixin.qq.com.evil.com`、`x.com.evil.com`、空串、`mailto:`）；`netflix_is_not_reported_as_twitter` 端到端断言错误文案不再串台；`host_of_strips_scheme_userinfo_port_and_case` 钉住 9 种噪音形态；`host_of_returns_none_without_a_host` 钉住 5 种无 host 输入；`domain_match_respects_label_boundaries` 钉住 `notweixin.qq.com` 与 `weixin.qq.com.cn` 不算匹配。两次受控变异：分类退回 `url.contains("x.com")` → 两条测试立刻红并打印出 Twitter 文案；`domain_is_or_subdomain_of` 改成 `host.contains(domain)` → `netflix.com` 被判成 `x.com` 的子域，测试红。

**证据：** `src/url_util.rs`、`src/fetch.rs::classify_url`、`src/wechat.rs::is_wechat_domain`；`url_util.rs` 行覆盖 98.89%，全量 1235 → **1244 passed**，行覆盖 86.04%。

### 封面扩展名清单曾有两份，改一份就会把过期封面推出去

**现象：** `cover::cover_image_path()` 里内联 `["png","jpg","jpeg"]` 作为偏好顺序，`ship::write_cover_bytes` 另有同名常量 `COVER_EXTENSIONS` 用于写新封面前清理旧文件。`ship.rs` 的注释自己写着「不清旧的，`cover_image_path()` 就会按 png → jpg → jpeg 取到过期那张」——把跨模块依赖写进了注释，却没有机制保证两份清单同步。

**根因：** 一个不变量（「这篇的封面只有这几种扩展名，按这个顺序挑」）被两个消费者各抄一份。新增一种格式时只改一处，就会留下双份文件：新封面写好了，`cover_image_path` 却按偏好顺序捡到旧的，日志里完全看不出异常。

**修复：** `COVER_EXTENSIONS` 移到 `cover/mod.rs` 作为唯一真源（`pub(crate)`），`cover_image_path` 与 `ship::write_cover_bytes` 都引用它；`ship.rs` 删掉本地常量。顺带把 `gallery_png_path` 注释里硬编码的 `{png,jpg,jpeg}` 改成指向常量。

**顺带补的测试缺口：** `cover_image_path` 被 `push_browser`（上传 thumbnail）、`preflight`（校验）、`app_article_commands`（检查）、`ship`（清理后落盘）四处消费，此前**零测试**。新增三条：偏好顺序（png 存在时优先于 jpg/jpeg，逐个加入文件验证）、作用域（别的文章的封面与 `.cover-gallery.png` 拼图不能被认成本文封面）、清单顺序钉住。

**防复发：** 受控变异把清单顺序改成 `["jpg","png","jpeg"]`，偏好顺序测试与顺序钉住测试同时红。`cover/mod.rs` 行覆盖 **97.54%**。

### 登录态过期只在远端才被发现，本地仍拼出一个必然被拒的 Cookie 头

**现象：** `push_browser` 的模块文档第一段就写着「re-run `moonpub login` when the cookies expire」，但 `build_cookie_header` 从不看 `session.json` 里的 `expires`。cookie 全过期后它照样拼出一个非空的 `Cookie:` 头，请求发到 `mp.weixin.qq.com` 得到一个裸 `ret` 码，用户看到的是微信的原始错误，不知道真正要做的是重新扫码。这条路径只在「隔了一段时间没推文章」时触发，日常连着推根本碰不到。

**根因：** 「本地能判定的事」被留给了远端报错。`session.json` 由 `cdp::save_session` 从 CDP 的 `get_cookies()` dump，而那张表里本来就有 `expires`（`-1` 表示不设过期，`session` 表示会话 cookie），信息一直在手上，只是没人读。同一件事还有第二个版本：`cdp.rs` 的保存与 `push_browser.rs` 的读取各写了一遍 `domain.contains("weixin.qq.com")`，两处都可能只改到一处。

**修复：** ①`wechat::is_wechat_domain` 按**域名后缀**判定并统一两处调用点——`contains` 会把 `notweixin.qq.com`、`weixin.qq.com.cn` 也算成微信域，把它们的 cookie 拼进头会让整次请求被拒；②把读 cookie 的逻辑抽成纯函数 `cookie_header_from_json(json, now_secs, retry)`：逐条剔除已过期项，全部过期时返回 `AppError::CookieSessionRequired` 且 message 明说「N 个 weixin.qq.com cookie 均已过期」，错误模板本来就会追加 `moonpub login` 的重试提示；③「一个微信 cookie 都没有」与「全部过期」分开报错——前者说明 session.json 内容不对，误报成过期会让人白扫一次码。

**保守方向的选择：** 过期判定只认「明确给出且已经过去」的 `expires`。`-1`、缺失、`null`、非数字一律当不过期。误判成过期的代价是让人重新扫码，误判成有效的代价只是一个被微信忽略的多余 cookie——所以两个方向的错误代价不对称，方向必须选对。

**防复发：** 六条测试分别钉住混合域筛选、全过期报错、缺失与过期的文案区分、畸形 JSON、过期判定的七个边界值（含「刚好到期」）、域名后缀匹配（含 `notweixin.qq.com` 与 `weixin.qq.com.cn`）。两次受控变异都被当场抓住：把 `cookie_is_expired` 改成恒 `false`，三条测试同时红；把 `is_wechat_domain` 改成恒 `true`，域名测试与筛选测试一起红。

**证据：** `src/wechat.rs::is_wechat_domain`、`src/push_browser.rs::cookie_header_from_json` / `cookie_is_expired` 及其 6 条测试；`push_browser.rs` 行覆盖 **25.54% → 44.09%**，全量 1229 → **1235 passed**，行覆盖 85.96%。

### SVG 超容回退把 JPEG 字节命名成 .png，上传时自称 image/png

**现象：** `prepare_image` 处理 SVG/SVGZ 时先 2x 光栅化成 PNG；一旦超过微信 1 MB 上限，会走 `compress_to_limit(..., force_jpeg=true)` 回退成 JPEG。但两条分支都把结果写进**调用方指定后缀**的临时文件，SVG 分支写死 `.png`——于是 JPEG 字节被命名为 `moonpub-img-xxx.png`。`wechat::mime_for` / `push_browser::mime_for` 都按**文件名后缀**选 `Content-Type`，上传 multipart 里就出现 `image/png` + JPEG 载荷。这类图正好是「复杂图表/大示意图」，平时小 SVG 测试走不到，失败只会在真实 push 时表现为微信侧的图片错误。

**根因：** 「字节是什么格式」和「文件叫什么后缀」在两个地方分别决定，且 SVG 分支的决定写成了常量。同一份代码里非 SVG 分支其实已经在事后嗅探魔数（`out.starts_with(PNG_MAGIC)`），说明这个不变量早就存在，只是没有收敛到一个出口。

**修复：** 把后缀选择收进 `src/image_prep.rs::write_temp`——它现在**只接收字节和源路径**，内部用 `extension_for_bytes()` 嗅探魔数决定 `.png` / `.jpg`，两个调用点都不再传后缀。这样「后缀跟着字节走」由构造保证，而不是靠每个分支记得写对。

**防复发：** `temp_extension_follows_the_bytes_not_the_source_name` 直接调用 `write_temp`，用**故意写错的源名**做双向断言：JPEG 字节传 `chart.svg` 必须得到 `.jpg`，PNG 字节传 `photo.jpeg` 必须得到 `.png`，并逐字节比对文件内容未被改动。做过受控变异：把 `.suffix(extension_for_bytes(bytes))` 改回 `.suffix(".png")`，测试当场红（`Some("png")` vs `Some("jpg")`），恢复即绿。

**顺带的优化：** `compress_to_limit` 的边长阶梯 `[1920,1600,1280,1024,800]` 对 1100 px 的图在前三档都不缩放，却对同一份像素各编码 3 次 JPEG + 1 次 PNG。新增纯函数 `compression_steps(width, height)`：原尺寸最多编码一次，之后只保留真正会缩小长边的档位；大图（4000×3000）的阶梯完全不变。三条测试钉住三种形状，另有 `resize_long_edge_lands_exactly_on_the_requested_edge` 钉住 `image` crate「缩放后长边正好落在目标值」这个假设。受控变异把 `else if !tried_current` 改回 `else`，两条阶梯测试当场红（得到 5 个重复的 `None`）。实测 `huge_photo_is_shrunk_under_the_limit` 单独耗时 **19.8s → 8.2s**。

**证据：** `src/image_prep.rs` 的 `write_temp` / `extension_for_bytes` / `compression_steps` 及其测试；`cargo nextest run --all-features` 全绿、`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 干净。

### 微信正文默认两端对齐，会把引用块里的短行拉散

**现象：** 2026-11-30 第 18 篇线上首屏，开头信息块里的「仓库：」被拉成「仓&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;库&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;：」，`github.com/qiaopengjun5162/moonpub` 被折成 `…/moonpu` + `b` 两行。**本地 `preview` 完全正常**，一进公众号后台就变形；第 19 篇用的是同一个开头，推上去同样带着这个问题（草稿 `100019586` 因此作废重推成 `100019593`）。

**根因：** 公众号正文容器默认 `text-align: justify`。渲染出来的引用块是 `<section style="padding/border/颜色…">`，没写 `text-align`，于是继承 justified 对齐。`**仓库**：<一长串 URL>` 这一行宽度超过容器，浏览器把它折成「仓库：」+ URL 两行，**短的那行不是末行**，justify 就把三个字撑满整行；URL 本身还会被 `word-break: break-word` 从中间劈开。

**修复：** 三处——正文根 `section`（`src/theme.rs::section_style()`，一次覆盖所有继承 justify 的子元素）、引用块自己的 `section`（`src/markdown/plain.rs::render_blockquote()`，显式写死不依赖继承），以及 `layout-audit` 新增的门禁（见下条）。

**防复发：** `src/markdown/plain.rs` 新增 `blockquote_forces_left_alignment_so_short_lines_are_not_justified`，断言引用块 HTML 里带 `text-align: left`。做过受控变异：删掉那条样式，测试当场红；恢复即绿。另外把「只在公众号里出现」的部分提前到发布前：`src/layout_audit.rs` 现在检查**根 `<section>`（或其祖先元素）必须声明 `text-align`**，并直接拒绝任何 `text-align: justify`。这条不是靠人眼，也不靠本地 preview——旧产物（第 18 篇那份 HTML）跑 `moonpub layout-audit` 会当场 `failed`，新产物通过。两条测试分别钉住「漏写要报」「祖先声明算数」，各做过受控变异（helper 恒返回 true、只扫自身不算祖先），都能让对应的那条当场红。

**验证：** 用 390px 视口重渲第 19 篇首屏，「仓库：」不再被拉散、URL 单独成行；`cargo nextest run --all-features` 全绿。

**教训（比这次修复更重要）：** 本地 `preview` 用的是我们自己写的 HTML 外壳，**没有微信那层默认样式**，所以「只在公众号里裂开」的问题本地永远复现不出来。验收排版必须至少做一次**窄宽度截图**或**手机预览**，不能只看桌面浏览器。而一旦某类问题被确诊，就该把它从「靠截图发现」升级成「发布前必查」——这次 `layout-audit` 的 `text-align` 门禁就是这么补上的；否则同样的事故只会在下一篇再发生一次，只是这次没人截图。

**证据：** 线上第 18 篇 `mp.weixin.qq.com/s/VhZs0yLxSmmQmW62ASkPaw`（已发布，改不了，作为反面样本保留）；第 19 篇修复前后 390px 截图对照。

### 分层靠约定，退化时没有任何东西会响

**现象：** Rust 只拦**循环**依赖，拦不住**方向**错误。`theme.rs` 里写一行 `use crate::ship;` 完全编译得过，评审时也只是一行 import，看着人畜无害——但它把「一张色卡」变成了「必须连着整个发布流程才能编译的模块」。这类退化单次影响极小，攒三个月就没人说得清分层在哪了。项目此前没有任何架构边界检查，全靠记忆和自觉。

**根因：** 分层是**意图**，不是编译器能推导出来的性质。它必须被写成可执行断言，否则每次赶工时的「先 import 一下再说」都会静默通过。

**修复：** `tests/module_boundaries.rs` 在源码文本上做一次极轻量扫描（去掉测试模块、行注释、块注释后收集 `crate::X`），钉住三条底线：底座不许反向依赖上层（`theme` / `html` / `json_util` 零依赖，`error` 不认识网络栈，`markdown` / `cover` 不认识推送与发布）；`app*` 命令层只许被同类依赖；规则引用的模块必须真实存在。

**防复发（这条是重点）：** 文本扫描类测试最大的敌人是**恒真**——规则写错名字、目录改名、切注释切过头，测试都会安静地绿着，什么都守不住。所以文件里额外有一条 `the_scanner_actually_sees_dependencies`：断言扫描到的文件数 ≥ 70、依赖边 ≥ 120，并且 `render->markdown`、`cover->theme`、`ship->push` 等五条已知边必须存在。等于给扫描器本身配了一个「它真的在工作」的证据。另有一条 `every_rule_names_a_module_that_exists`，防止规则指向已改名的模块后变成空转。

**验证：** 往 `theme.rs` 顶部插入 `use crate::ship as _violation_probe;`，测试立刻以退出码 100 失败并打印「底座模块开始踩业务了」；删掉即恢复。

**证据：** `tests/module_boundaries.rs`（6 条测试，含扫描器自检与注释剥离的单测）。

### 覆盖率 85% 只证明代码被执行过，不证明改错了有人发现

**现象：** 仓库有 1188 个测试、行覆盖 85.34%，「测试很扎实」这个结论一直只是**推断**。实际上从未验证过核心问题：把某行实现改错，会有测试红吗？此前做过十几次「变异验证」（删掉 SVG 里的 `<text>`、往文档塞一行 `theme: gallery`、把断言目标改掉），每一次都是人肉操作、跑完即弃，没有任何一次被自动化。这正是历史教训「13 条测试断言脚本里有没有这段代码，却没有一条验证分支」的同一个病，只是那次是偶然发现。

**根因：** 覆盖率是**过程**指标（这行执行过），测试硬度是**结果**指标（这行错了会不会被发现）。两者之间隔着一整类假测试：只断言 `is_some()` 不看值、只走 happy path、断言写成 `assert!(result.is_ok())`、循环里 `assert!(true)`。这些形态都能把覆盖率刷到 100%，却抓不住任何一个真实错误。

**修复：** 引入变异测试（`cargo-mutants` 27.1.0，版本钉死）——它把 `==` 改 `!=`、`+` 改 `-`、返回值换成 `String::new()`，再跑一遍测试；红叫「抓住」，绿叫「存活」，存活即「这段逻辑没有任何断言在管」。三层落地：`scripts/mutants.sh`（本地，默认只测相对 `origin/main` 改动的行）、`.cargo/mutants.toml`（口径：nextest、超时、exclude 必须写理由）、.github/workflows/mutants.yml`（每周一测「最近 7 天的改动」，单片上限 40 个，超了按周号切一片，存活就红）。

**为什么不做成每次 push 都跑（实测成本）：** 一个变异体 = 一次重编译 + 一次全量测试，本机实测约 **100 秒/个**，全项目约 4200 个 → **100 小时以上**；而且 `-j` 加上去只会让每个变异体同比变慢（并行把机器打满），wall time 约等于串行。每次 push 都跑，最后一定被 `continue-on-error` 掉，那还不如不做。周更 + 改动行 + 单片上限（`--max-mutants`）是可持续的形态：范围跟着当下的改动走，成本被上限钉死；代价是改动特别大的一周只覆盖其中一片，这一点写进了 workflow 注释，不当成「都测过了」。

**踩到的两个坑：**

1. `cargo-mutants --version` **直接调用会退出 1**——它是 cargo 子命令，只认 `cargo mutants --version`。配上 `set -euo pipefail`，症状是「脚本什么都不打印就退出 1」，看起来像环境问题。
2. `timeout_multiplier = 2.0` + 8 路并行，把 7 个**已经被属性测试抓住**的变异体记成了 `Timeout`——变异体确实被抓住了，但整套测试跑完前被 SIGTERM 打断（`image_prep::tests::huge_photo_is_shrunk_under_the_limit` 一条在 8 路并行下从 6 秒涨到 22 秒）。**超时阈值必须按并行后的真实耗时定，不能按空闲基线定。** 现在 `jobs ≤ 4`，`timeout_multiplier = 3.0` 配合 `minimum_test_timeout = 120`（倍数管「比基线慢多少」，下限管「基线本身很短时别定太紧」）。

**防复发：** 每周 job 存活即红，`exclude_re` 必须写理由；文档明写「不要用 continue-on-error 换绿灯，那等于把这条门禁也变成假装覆盖」。

**证据：** `scripts/mutants.sh`、`.cargo/mutants.toml`、`.github/workflows/mutants.yml`、`docs/TEST_COVERAGE_ZH.md` 的「变异测试」一节。

### 变异测试第一次真跑就红：真外部入口用「失败路径」测，不靠 exclude 换绿

**现象：** 变异测试门禁建立后连红三天。11-29 两次是同一个脚本 bug：`mktemp -t moonpub-mutants-diff` 在 CI 的 GNU coreutils 上直接报 `too few X's in template`（macOS 的 BSD 版正常，本地测不出来），已用 `35c6992` 改成 `.XXXXXX` 模板。11-30 脚本第一次真正跑完，40 个变异体里 **16 个存活**，门禁红。

**根因：** 存活的不是一类东西，硬凑成「补测试」或「exclude」都会做错。逐个看：

1. `provenance.rs` 的 3 个是真缺口——`load` 的 `NotFound` guard 换成 `true` 会把任何 IO 错误伪装成「老产物没有记录」；`short_hash` 换成空串/`xyzzy` 让警告里的哈希缩写失真。
2. `push.rs` / `push_browser.rs` 的 4 个是 `report.is_verified()` 的 match guard——收尾那行「✓ done」只在复核通过时打，但这段逻辑埋在要真浏览器的函数里，测试碰不到。两处还是**同逻辑的两份拷贝**。
3. `push_browser.rs` 的 9 个是把 `push_article_cookie` / `push_wechat_draft_cookie` 整个函数换成 `Ok(常量)`——这两个是真 Chrome 入口，项目约定不追求单测，`--lib` 模式更抓不到。

**修复：**

- provenance 补三条针对性测试：非 `NotFound` 的读错误必须如实报、`short_hash` 留前 12 位且不同输入能区分、警告同时显示新旧两个缩写。后来暴露的 `Drift::is_clean` 恒真 / `&&`→`||` 存活又补了「三个字段逐个单独置脏」那条——只测「全干净→true」守不住这种变异。
- 把收尾逻辑从两条推送路径抽成纯函数 `publish::configure_closing_line(Result<ConfigureReport, String>) -> String`，一处测试覆盖三条分支（复核通过 / 未通过 / 自动化出错），同时消除两份拷贝。`is_verified()` / `summary()` 原有的测试只测语义，测不到调用点的 match guard——抽出来才让调用点本身可测。
- cookie 两个入口加一条**失败路径**测试：传非 `.md` 路径，函数在进浏览器之前必须返回 `Err(InvalidArticlePath)`。变异把整个函数换成 `Ok(常量)` 后这条必然红——不需要真 Chrome。

**防复发：** 凡是「真外部依赖入口」（浏览器、网络、文件系统根路径）导致变异存活，先找它的**前置校验失败路径**：那条路径通常不需要外部依赖就能跑到，足以区分「真的做了工作」和「假装成功」。不要因为它叫「入口」就直接 `exclude_re`——那是把门禁变成假装覆盖。只有纯文案、无行为差异的等价变异才写 exclude 并注明理由。

**验证：** 全量 `cargo nextest run --all-features` 1221 passed；`cargo fmt --check` / `cargo clippy -D warnings` 干净。受控变异：把 cookie 入口的 `.md` 校验 guard 改成恒假，失败路径测试当场红（报 `NoDraftJson` 而非 `InvalidArticlePath`），恢复即绿——证明测试不是恒真。

**证据：** `src/provenance.rs`、`src/publish.rs`（`configure_closing_line`）、`src/push.rs`、`src/push_browser.rs`；CI mutants run 46411396423（16 存活的完整清单）。

### 变异测试报的「存活」可能是门禁自己的假阴性：没重编译的 job 拿旧二进制跑测试

**现象：** 2026-12-13 给 radar 抓取补门禁时，同一份源码两次跑出互相矛盾的结论。第一轮（`cargo mutants` 默认 copy 模式 + `--jobs 4`，外面导出了共享 `CARGO_TARGET_DIR`）把 `default_search_url` 的整函数替换记成存活，可它的单测 `default_search_url_maps_list_platforms` 断言的正是三个精确 URL；同一轮还报 `delete match arm "quot"` 存活，而 `decode_entities_handles_numeric_refs_without_double_decoding` 里的 `&quot;a&quot;` 断言恰好钉住它。改成 `--jobs 1` 重跑，这两条都变成抓住。**结论错了的不是测试，是门禁自己。**

**根因：** 变异根本没被编进二进制，测试跑的是别的 job 留下的旧产物。copy 模式给每个变异体 reflink 一份源码树（`mutants.out/debug.log`：`Copied source tree ... reflink_used=true temp_dir=...cargo-mutants-*.tmp`），但若外面设了 `CARGO_TARGET_DIR`，所有 job 的产物写进同一个目录：4 路并行时 job A 刚产出的 `moonpub` 产物比 job B 刚被改写的源文件更新，cargo 按 mtime 判 fresh，直接跳过重编译。判据在每个变异体自己的日志里，肉眼可查：被误记的那条 `mutants.out/log/src__radar__scrape.rs_line_47_col_5.log` 构建段里**没有 `Compiling moonpub`**，只重放了上一轮的旧警告（指向 `src/radar/scrape.rs:62:19` 的 `Fetched is never constructed`，而当时那份源码里该结构体在 87 行且真的被构造）；同一轮被正确抓住的那条（379:9）第 29 行就是 `Compiling moonpub v0.4.46 (/private/.../cargo-mutants-wt-mutants-YGc91U.tmp)`。那一轮 54 个日志只有 15 个真的重编译，剩下 39 个结论（含 12 条「存活」里的 8 条）是拿旧二进制测出来的。

第二个独立根因是**孤儿进程**：上一轮 `nohup cargo mutants --in-place` 在宿主终端被回收后没死（`ps -o ppid` 显示 PPID=1，又自己跑了 25 分钟），它持续把「HEAD + 变异」写回工作树。表现是：我把新测试 `cp` 进那棵树、`cargo nextest run radar::scrape` 29 条全绿，一分钟后 `cargo clippy` 却在同一文件上报 `find_open_tag` 三个参数未使用——文件已被换成 `fn find_open_tag(...) { Some(1) /* ~ changed by cargo-mutants ~ */ }`。`--in-place` 跑着的时候，那棵树不属于你，期间的任何编辑与验证结论都不成立。

**修复：** 孤儿用 `kill -TERM` 停掉（cargo-mutants 收到信号本会还原工作树，但这次没还原干净，仍以 `git checkout -- src/radar/scrape.rs` 收口），换一棵干净的树重跑。跑法定成：独立 worktree + 独立 `CARGO_TARGET_DIR` + `--jobs 1`。`scripts/mutants.sh` 现在在检测到外部 `CARGO_TARGET_DIR` 时把 `JOBS` 强制降到 1 并打印原因——假阴性不该依赖使用者记得这条。

**防复发：** 八条机械动作。①看到 MISSED 先判可信度再补测试：`mutants.out/log/<那个变异体>.log` 里必须出现 `Compiling <crate>`，没有就说明变异没编进去，这条 MISSED 不作数。②开跑前 `pgrep -fl cargo-mutants` 确认没有上一轮遗留（`pkill -f "cargo mutants"` 打不中，真实进程名是 `cargo-mutants`，中间是连字符）。③长任务要么用自己的进程组启动并记下 pid，要么每轮结束确认没有遗留：托管终端复用会打断上一个后台任务（cargo-mutants 报 `ERROR interrupted phase=Test`），`nohup` 起的又可能变成 PPID=1 的孤儿继续改树。另外 `--in-place` 与 `--jobs` 互斥（`error: the argument '--jobs <JOBS>' cannot be used with '--in-place'`），「串行 + 隔离」只能二选一：`--in-place` 独占工作树，或 copy 模式 + `--jobs 1` + 独占 target dir。④Timeout 要分清是「机器慢」还是「变异造成死循环」：串行重跑仍然超时，且日志里是 `has been running for over 60 seconds` + SIGTERM，那就是死循环——扫描循环必须自己保证前进（这里给 `extract_from_feed` 加了 `from = (block_end + close.len()).max(from + 1).min(raw.len())`），否则「整函数替换」型变异体只会红在超时里，断言永远抓不到它。守卫自身会带来一条等价变异（`from + 1` → `from * 1`，真实输入下 `block_end + close.len()` 恒大于 `from + 1`，`max` 永远选不到守卫那一侧），按 2026-11-30 那条的口径写进 `exclude_re` 并写明为什么等价，别顺手把整条排除掉。⑤ 但 `Timeout` 不等于「没抓住」：`src/radar/scrape.rs:331:29: replace + with - in extract_from_html` 那一轮的日志里已经有 6 条 `FAIL [`（短输入当场 `attempt to subtract with overflow`），只因还有一条测试振荡到 SIGTERM，整条就被记成 Timeout。先读那条自己的日志再动手：有 FAILED 就说明断言已经在工作，要修的是「为什么会有测试能挂死」，不是「再补一条测试」。⑥ 加「前进守卫」要先问它会不会把已经能抓住的变异变成等价。同样是扫描循环，`extract_from_feed` 加守卫是净收益（前进量算错会连带把内容切片算错，断言看得见）；而 `extract_from_html` 的 `pos = abs_start + 1` 加 `.max(pos + 1)` 恰好相反：振荡被修好后每轮算出的 `abs_start` 仍然正确，重复标题又被 dedup 吞掉，变异体从「6 条测试红」退化成「只是慢一点」，本来能报的信号反而没了。这种地方该消灭的是「手算游标」本身：`for (abs_start, _) in text.match_indices(tag)` 把前进保证交给标准库（三个 needle 都是 3 字节，同一个 needle 不可能在上一次命中的 +1 / +2 处重新开始，所以「跳过整个 needle」与「只进 1 字节」取到的下标集合完全相同）；同理 `floor_char_boundary` 从 `while` 改成 `for _ in 0..3`（UTF-8 一个码点最多 4 字节，往回最多退 3 步），「不前进的改法」就从死循环变成返回错值。⑦ 写 `exclude_re` 有两条必做的核对：一是它**是正则**——`replace [<] with [<=]` 里的 `[<=]` 是字符类（只匹配一个字符），裸写的 `replace + with *` 里 `+` / `*` 是量词，两条都永远匹配不上且不报错，所以写完要用 `cargo mutants --list` 数条数确认真的变少（本轮 153 → 144，九条全中才算），含 `|` 的用 TOML 单引号字串再转义；二是「等价」的理由靠的是**别的代码事实**（wechat arm 与 `_` 兜底同 URL、`<script` 与 `</script>` 第 2 个字节不同、strip 会吃掉前导 `>`、`is_good_title("")` 为假、`floor_char_boundary` 先把端点 clamp 回 `len`），这些事实一变，排除就从「合理」变成静默漏洞，所以要有一条测试专门钉住它们本身，现例是 `radar::scrape::tests::excluded_equivalent_mutants_keep_their_premises`——它不断言任何变异体，只断言「为什么这两处等价」的那五个事实还成立。 ⑧ 坐标漂移是**静默**的，而且「人工读源码行号」也会读错：`exclude_re` 按 `file:line:col` 匹配，上方插行后规则不再命中，而 cargo-mutants 不报「某条 exclude 谁都没匹配上」，于是等价变异体重新变成存活项，看起来像「测试退化了」。更阴的是 `delete match arm` 记的是 **pattern 所在行**，不是 arm body 那行——2026-12-13 我逐行读源码判定「`73:9` 那条没漂」，实际漂成了 `72:9`（同一个 arm，body 在 73 行），把失配数从 9 报成 7。判据只有一个：改过 `src/**` 的 PR 合并后，重钉前后各跑一次 `cargo mutants --list --file <f>`，两份列表的 `diff` 应当**只少掉重钉那几条、不多不少**（本轮 232 → 223，正好 9 条），少一条都不算过。别用裸 `--module`：`cargo mutants --list --module radar/scrape` 不是合法组合，它只打 Usage 错误（2026-12-13 实测 cargo-mutants 27.1.0：报 `error: unexpected argument '--module' found`、自身 exit=1、stdout 为空；真正危险的是接管道之后——`… 2>/dev/null | wc -l` 拿到 0 且**管道退出码是 0**，`… | grep -c '^src/'` 拿到 0，于是「0 条」看起来像「全部已排除」），据此得到的「无漂移」结论无效。要按模块列必须走 `./scripts/mutants.sh --list --module <m>`（脚本把 `--module` 展开成 `--file`）。

**边界：** 这条只说明「并行 + 共享 target 的 MISSED 不可信」，不说明串行就绝对正确——串行时若工作树被别的进程改写，结论同样作废，所以判据始终是「日志里有没有 `Compiling`」加「跑之前有没有遗留进程」。它不负责解释 2026-11-30 那批「16 个存活」到底有多少是真的——那一轮的 job 配置没有留档，所以它的结论只能当成「当时那台机器上看到的结果」，不能当成跨轮可比的基线（要可比，就得把 `--jobs` 与 target dir 一起记进报告）。

**证据：** `mutants.out/log/src__radar__scrape.rs_line_47_col_5.log` 与 `..._line_379_col_9.log` 的对照（同一轮、同一种 job 配置，只差一个 `Compiling` 行）；`grep -l "Compiling moonpub" log/*.log | wc -l` = 15 / 54；`scripts/mutants.sh` 的 `CARGO_TARGET_DIR` 检测；新增测试见 `src/radar/scrape.rs` 的 `scrape_radar_*` / `decode_entities_resolves_every_named_entity` / `decode_entities_leaves_malformed_numeric_refs_literal` / `split_curl_status_needs_a_bare_three_digit_tail` / `looks_like_feed_accepts_each_marker_on_its_own`。串行重跑那一轮报的 6 个存活 + 2 个超时对应 `extract_from_feed_survives_an_item_without_a_title` / `extract_from_feed_skips_a_tag_prefix_that_is_not_an_item` / `looks_like_date_stops_at_twelve_chars` 三条测试与 `extract_from_feed` 的前进守卫，两条等价变异记在 `.cargo/mutants.toml` 的 `exclude_re`。紧接着的第二轮（同一跑法，改动行撑到 159 个变异体）报 **16 存活 + 4 超时**，而 `grep -l "Compiling moonpub" log/*.log | wc -l` = **160 / 160** —— 这一轮的存活是真结论。逐条处置后：`exclude_re` 从 2 条涨到 9 条，`radar::scrape` 的测试从 32 涨到 37（新增 `default_search_url_pins_every_registered_platform` / `is_good_title_counts_visible_chars_on_both_sides_of_the_minimum` / `strip_html_tags_drops_tags_and_keeps_the_text_between_them` / `floor_char_boundary_walks_back_without_overshooting_start` / `excluded_equivalent_mutants_keep_their_premises`），`extract_from_html` 改 `match_indices`、`floor_char_boundary` 改有界循环。第三轮定向复跑：144 个变异体 / 37 分钟 = **139 抓住 / 0 存活 / 0 超时 / 5 无法变异**，145 份日志全含 `Compiling moonpub`，`./scripts/mutants.sh` 退出码 0。三轮的逐条对位表见 `writing/operations/2026-12-13-12个热点站实测与radar接入.md`。

**2026-12-15 补：Timeout 的第四种成因——同一台机器上别的会话的变异轮，而且它只伪造「超时」，不伪造「存活」。** 给 `src/youtube/cli.rs` 收口那一轮（91 个变异体，`./scripts/mutants.sh --lib --module youtube/cli`）报 **抓住 67 / 存活 0 / 超时 6 / 无法变异 18**，脚本 exit 1。6 条超时逐条按 `outcomes.json` 里那条自己的 `log_path` 打开（`250:5` 有两个整函数替换，第二个起的日志文件名带 `_001` 后缀，按「行:列」自己拼就会读到别人的），**六份日志都同时含 `Compiling moonpub` 与 `test result: FAILED`**：`merge_tags` 的三条红在 `repeated_tags_merge_in_first_seen_order`，`Chosen::label -> ""` 红在 `chosen_labels_are_wired_to_the_matrix`，`is_dry_run` 的两条红在 `the_execute_guard_only_runs_when_both_halves_agree`。断言一直在工作，`Timeout` 是记账错误。

慢下来不是本轮的事：那一晚同时有 3 个 `cargo-mutants` 在跑（不同 worktree、不同会话），`uptime` 的 load average 到 **344**，`--lib` 的基线 build 从上一轮的 156 秒涨到 **579 秒**，`image_prep::tests::huge_photo_is_shrunk_under_the_limit` 单条测试跑了 24 分钟（`ps -o etime`，空载时不到 1 秒）。工具按基线自动设的测试超时**反而更宽**（上一轮 120 秒且 0 超时，这一轮 165 秒却超了 6 条）——阈值变松而结果变差，就只能是争用，不是断言变慢。所以 `--jobs 4` 那个上限**只约束单个 run，不约束这台机器**；跨 worktree 的并发它看不见，`pgrep -f cargo-mutants` 也只看得见进程、看不见它们的负载归属。

处置不是放宽 `timeout_multiplier` 把红灯调成绿灯（那会让真正的死循环变异体一并变成「通过」），而是**同范围定向复跑**：`cargo mutants --test-tool nextest --jobs 2 --file src/youtube/cli.rs --re 'merge_tags|Chosen::label|is_dry_run' --timeout-multiplier 12 --minimum-test-timeout 600 -o target/mut-yt-cli-3 -- --lib`。三个细节都是刻意的：`--re` 选的是这三条函数名下的**全部 10 个**变异体，不是只挑超时那 6 个——只补红的那几条，等于把「剩下 4 个为什么不用重跑」留给下一位读者猜；`--minimum-test-timeout` 是给争用留余量，与「变异体永不返回」那种超时是两回事，复跑若还超时就该怀疑代码而不是怀疑机器；`-o` 让复跑写进自己的目录，否则它会把第一轮的 `mutants.out/`（74 MB、92 份逐条日志）整个盖掉——**被覆盖的那一轮就没法再对账**。

边界：这条只说明「Timeout 可能是记账错误」，不提供反向保证——日志里没有 FAILED 的 Timeout 仍然是真缺口或真死循环。开跑前 `uptime` 与 `pgrep -fl cargo-mutants` 两个都要看：只有自己的 pid 在、load 在本机核数量级，这一轮的数字才可以写进进度表。

### 「我这能跑」不等于「部署机能跑」：SVG 里的文字在 Linux 上是整段消失的

**现象：** 2026-11-29 升级 resvg 时补了一条「真画字形」的测试。本地 macOS 绿，CI 的 ubuntu runner 红，失败信息是「53 个系统字体，`<text>` 画出 0 像素」。这不是测试环境瑕疵：在 Linux 上跑 `moonpub push`，正文图里**每一段 SVG 文字都会消失**——图还在，框和线都在，标签全没了。用户看到的是「我写了带文字的流程图，推上去剩一堆空框」。

**根因：** usvg 的 `Options::font_family` 默认写死 `"Times New Roman"`，只在 SVG 自己没写 `font-family` 时才用到。macOS 系统自带这个字体，所以本机怎么测都正常；一个干净的 Ubuntu runner 加载了 53 个 face，里面没有 Times New Roman，于是 resvg 找不到字体就**静默跳过**整段文字——不报错、不警告、PNG 照常产出。这是**既有缺陷**：resvg 0.45 的默认值也是 Times，跟这次升级无关；只是过去唯一的 SVG 测试只画了一个 `<rect>`，永远碰不到字体路径，于是这个 bug 活了很久，从来没有任何一次 `cargo test` 见过它。

**修复：** 新增 `default_font_family()`：按 sans-serif 优先级（Helvetica / Arial / DejaVu Sans / Liberation Sans / Noto Sans + 三个 CJK 族）挑一个**数据库里确实存在**的族，都没有就用第一个 face，最后兜底通用族 `sans-serif`。结果缓存在 `SVG_DEFAULT_FAMILY`，不会每张图扫一遍数据库。另外保留一条提示：字体库为空且 SVG 含 `<text>` 时往 stderr 说一句「本机没有可用字体，图里文字会缺失」，别让作者 push 完才发现。

**防复发：** 两条测试分工明确。`default_family_is_one_the_database_actually_has` 守「返回的名字真的在库里」——否则等于把 bug 换个写法留着（把默认值从一个不存在的字体换成另一个不存在的字体，现象完全一样）。`svg_text_is_drawn_when_fonts_are_available` 在两种真实环境里说真话：有字体时必须真的画出像素（守 harfrust/skrifa 这条新字体栈），没字体时只断言仍产出尺寸正确的合法 PNG 并把已发过的提示当已知状态——**把「没字体」伪装成通过，比红着更有害**。

抽象出来的一条：凡是依赖**系统资源**的代码路径（字体、locale、临时目录、shell、时区、`/proc`），都必须有一条能在干净 Linux 上跑的测试，并且要意识到「本机通过」这件事对这类路径的证明力接近于零。这次之所以能抓到，纯粹是因为升级依赖时顺手补了一条更真实的测试——而不是因为有人想到了「Linux 可能没字体」。

**证据：** `src/image_prep.rs`（`default_font_family` / `SVG_DEFAULT_FAMILY` / `has_text_element` / `rasterize_svg` 的提示 + 3 条测试）。验证：修复前 CI（run 46268414788）红，报「53 fonts loaded」仍 0 像素；修复后 CI（run 46268843406）五个 job 全绿；本地 `cargo nextest run --all-features` 1188 passed、行覆盖 85.34%。

### 「检查通过」的价值，取决于「检查了哪些东西」是否也被固定下来

**现象：** 2026-11-29 盘点时，本机 `cargo deny check advisories` 报了两条 `error[unmaintained]`（`rustybuzz` 0.20.1、`ttf-parser` 0.25.1），而当天上午 09:34 CI 的 `daily-health` 对**同一份 `Cargo.lock`** 报 `advisories ok`。两个结论互相矛盾，且恰好这两条是仓库里**唯一**的 unmaintained 问题——也就是说，只看 CI 的话，这条门禁对实际存在的风险一条都没抓到，而它每天还在打印「ok」。

**根因：** 不是配置写错，是**工具自己改了默认值**。cargo-deny 0.22.0（2026-11-19）把 `advisories.unmaintained` 的默认 scope 从 `all`（整张依赖图）改成了 `workspace`（只查工作区直接依赖）。`rustybuzz` / `ttf-parser` 都是传递依赖（`resvg → usvg →` 字体栈），正好落在新默认的盲区里。而工具版本没有任何地方记录：CI 用 `cargo install cargo-deny --locked`（装最新）+ 固定缓存 key，恰好装到 0.22.x；本机是 0.19.0。于是「这条门禁到底查什么」实际上由「谁在什么时候装了什么版本」决定，谁都没写下来。

顺带查出第二个问题：workflow 里缓存的 `~/.cargo/advisory-db`（**单数**）是 `cargo-audit` 的路径，cargo-deny 用的是 `~/.cargo/advisory-dbs`（**复数**，带 hash 后缀的子目录）——那一行缓存从来没生效过。这次算侥幸：如果它生效了，每日巡检会一直复用缓存里那一天的知识库，「RUSTSEC 数据库每天都在长」这个立论就被自己的缓存废掉了。

**修复：** 没有写 `ignore`，而是根治。resvg 0.45.1 → **0.50.0**：usvg 0.50 已经把 `rustybuzz` + `ttf-parser` 换成了 `harfrust` + `skrifa`，两个被公告的 crate 直接从依赖树消失（`cargo update` 输出里能直接看到 `Removing rustybuzz` / `Removing ttf-parser`）。调用面出乎意料地小：7 处 `resvg::` 全在 `rasterize_svg` 一个函数里，升级后 `cargo check` 零报错；MSRV 1.85 低于项目的 1.88，edition 2024 本来就一致；顺带消掉了一份重复的 `zune-jpeg`（0.4.21 / 0.5.15 → 只留 0.5.15）。配置侧在 `deny.toml` 显式写 `unmaintained = "all"`，并把「为什么不吃默认值」写进注释。工具侧新增 `scripts/supply-chain.sh`：版本钉死 0.22.2，本地版本不符时**报错退出（3）并给出安装命令**而不是静默降级跑；CI 用 `--install` 自动补齐。workflow 的缓存 key 从 `cargo-deny-Linux` 改成 `cargo-deny-0.22.2-Linux`（版本变则缓存自动失效），并删掉那行无效的 advisory-db 缓存。

**防复发：** 补了一条 `svg_text_is_drawn_when_fonts_are_available`。原来唯一的 SVG 测试只画一个 `rect`，字体后端整个换掉也会全绿——真正的故障形态是「push 之后发现正文图里的文字没了」。新测试真画字形并断言像素非空，做过变异验证（删掉 `<text>` 立刻红）。断言只用拉丁字母：中文是否出字取决于系统字体，干净的 CI runner 未必有，拿它做断言会造成假红。

更一般的那条：**门禁类工具（cargo-deny、cargo-audit、clippy、coverage 脚本）都可能在升级时改变「默认检查范围」，而这类变更不会让任何测试变红——它只会让红灯变绿。** 遇到「同一个输入两个结论」时，先分清是配置问题还是版本问题：把两边版本都打出来，别猜。

**证据：** `Cargo.toml`（`resvg = "0.50"`）、`Cargo.lock`（rustybuzz / ttf-parser 消失）、`deny.toml`（`unmaintained = "all"` + 注释）、`scripts/supply-chain.sh`（新文件）、`.github/workflows/daily-health.yml`（缓存 key 带版本、去掉 db 缓存）、`src/image_prep.rs`（新测试）。验证：`./scripts/supply-chain.sh` 退出 0 且输出 `advisories ok, bans ok, licenses ok, sources ok`（包含 `unmaintained = "all"` 的全图扫描）；`cargo-deny 0.19.0` 与 `0.22.2` 现在读同一份配置给出同一结论；`cargo nextest run --all-features` 1188 passed；`image_prep` 9 条全过。

### 一条「禁用」规则如果只有读者会执行，就等于没落地

**现象：** 用户 2026-11-22 明确否决黄色系配色。此后 `docs/LAYOUT_RECIPES_ZH.md` 顶部写了一整段说明，发布 SKILL 里也抄了一份清单。但 `moonpub layout-recipes` 打印的十二个配方里，仍有八个用被禁主题（`paper` / `newsletter` / `gallery` / `fieldnote` / `editorial` / `warm` / `letter` / `zen`）；文档正文里每个配方示例直接给 `theme: gallery`、`theme: paper`，指望读者先读到顶部警告、再自己把下面十几处替换掉；`cover` 在只设 `theme:` 时静默回落到 `editorial`（暖米褐）。同一条规矩三个出口，没有一个被代码执行。

**根因：** 规则被写成了「文档」——文档是给读者看的，不是给程序执行的。判据分散在四处（向导菜单常量、文档散文、SKILL 副本、`cover` 根本没有判据），每处都能单独漂移；更关键的是没有任何测试以「数据/文档里是否还留着被禁项」为失败条件，于是「守住这条线」的实际执行者是用户本人。这与 D19「封面静默 fallback」是同一种病：**约定没有被任何一次 `cargo test` 见过**。

**修复：** 判据收拢成一份常量（正文 `theme::YELLOWISH_THEMES`，封面 `cover::YELLOWISH_STYLES`），三处消费者都从它取：向导菜单标「偏黄」、`layout-recipes` 的推荐位（并单列一行「⚠ 偏黄（不推荐）」）、`cover` / `ship` 的隐式回退提示。配方与分组数据整体换成非黄主题，聚光主题改指 `classic` / `notebook` / `forest`；文档同步替换，顶部说明从「下表出现它们的位置请自行替换」改成「已经替换好，可以直接抄」。提示只在用户没点名风格时出现——显式 `--style warm` 是他自己的选择，不再啰嗦。

**防复发：** 三道闸门。`no_recipe_recommends_a_disabled_yellow_theme` 守推荐数据；`layout_recipes_doc_never_suggests_a_disabled_theme` 守文档里**可执行**的两处（`推荐主题：` 行的反引号名字、`theme:` 示例值）——只扫这两处、不扫正文叙述，否则红线说明段自己会命中；`yellow_hint_only_fires_when_the_user_did_not_pick_a_style` 守提示边界。文档测试做过受控变异：往文档追加一行 `theme: gallery` 立即变红，删掉即恢复。

**证据：** `src/theme.rs`（`YELLOWISH_THEMES` / 文档契约测试）、`src/cover/mod.rs`（`YELLOWISH_STYLES` / `style_origin` / `implicit_yellow_hint`）、`src/protocol/layout.rs`（配方数据 + 标注行）、`src/app_article_commands.rs` 与 `src/ship.rs`（两个提示接线点）。真机 `moonpub layout-recipes` 推荐位零被禁主题；`cover` 三种边界（无 theme / theme 推导 / 显式 `--style`）实跑各验一次；1185 passed、行覆盖 85.33%。

### 配置文案也是用户文本：footer 里的一句 `<script>` 变成真标签

**现象：** 一篇探测稿在 `[footer]` 配置段写 `description: 描述 <script>x</script>`、`follow_text: 关注 <img src=x onerror=alert(2)>`，在 frontmatter 写 `footer_qrcode_note: 扫码 <div>`、`footer_qrcode: https://x.example/" onerror="alert(1)`。成品 HTML 里这些全是**真标签、真事件**：`<script>` 会执行、`onerror` 被注入到二维码 `<img>` 上。本地预览是在浏览器打开的，这是可直接触发的脚本执行面。

**根因：** `footer.rs` 里定义了 `html_escape()`，但只用在品牌卡片三字段（`brand_name` / `brand_avatar` / `brand_bio`）；其余六个文案字段（`divider` / `title` / `description` / `rules` / `qrcode_note` / `follow_text`）全部裸拼，两个 URL 字段（`qrcode` / `follow_image`）进 `src` 既不转义也不过协议过滤。前几轮的直觉是「渲染器里的用户文本要转义」，但 footer 走的是**另一条渲染路径**（配置 → 模板），被漏在审计之外。把「配置」当成可信常量，是这类漏洞的共同心理根源。

**修复：** ① 六个文案字段一律 `html_escape`；多行字段（`description` / `rules` / `qrcode_note`）走新增的 `escaped_multiline()`——**先转义文本、再把换行换成 `<br>`**，顺序反了要么把 `<br>` 转掉、要么留着注入。② 两个 URL 字段的 http(s) 分支走 `html_escape(safe_destination(x))`，先按**原始** URL 判协议、再转义（`https://…" onerror=…` 里的引号由转义封死在属性值内）；本地路径转出的 data URI 不过协议过滤（base64 会被换成 `#`），但仍转义防引号截断。③ 品牌头像 `avatar` 进 `src` 补上协议过滤。

**防复发：** 进程级契约 `escape_contract::footer_copy_and_urls_cannot_inject_markup` 用真实二进制渲染一份带 footer 配置和 frontmatter 覆盖的稿子，断言成品没有 `<script>` / `<div>` / `<img src=x` / `onerror="alert(1)`，且反转义后读者看得到字面标记、我们自己的 `<br>` 换行仍在。受控变异把 `description` 改回裸拼、把 `qrcode` 的转义去掉，契约立刻红。

**证据：** `src/footer.rs`（`escaped_multiline()` + 九处调用）、`tests/escape_contract.rs`。探测稿修复前 `<script>` / `<div>` / `onerror="alert(1)` 全部命中，修复后全为 0；182 篇语料新旧二进制 HTML **逐字节零变化**（仓库里没有在 footer 写危险标记，确认不误伤正常输出）。955 passed，覆盖率 79.41%。

### `href` / `src` 只转义还不够：协议本身也要过一遍

**现象：** 一篇探测稿里写 `[点我](javascript:alert(1))`、`![图](javascript:alert(3))`、`:::figure` 的 `image: javascript:alert(5)`，渲染出的 HTML 里这些目标原样保留。转义已经做对了（引号截不断属性），但浏览器照样会把一个合法的 `javascript:` 当协议执行。公众号后台大概率会过滤，**本地预览的浏览器不会**——从 RSS / 抓取内容里来的一条恶意链接，点一下就能执行。

**根因：** 此前所有目标只做了 `html_escape`，它解决的是「属性被引号截断」；协议是属性值的正常内容，转义动不了它。

**修复：** 新增 `src/html.rs::safe_destination()` 作为唯一入口，只放行 `http` / `https` / `mailto` / `tel` 与不带协议的相对地址，其余协议换成 `#`。判协议时按浏览器口径忽略前面的空白与控制字符、大小写不敏感；实体编码的协议头里的 `&` 会被转义成 `&amp;`，解码后只是普通文本。`inline.rs` / `blocks.rs` / `plain.rs` 的所有 `href=` / `src=` 拼接点统一接入，包含引用式链接、块级图片、`:::figure` 的 `image:`、`:::compact-links` 的 URL。

**防复发：** 进程级契约 `escape_contract::dangerous_url_schemes_never_reach_an_attribute` 用真实二进制扫所有属性；单测覆盖危险协议与正常目标各一组。受控变异把 `safe_destination()` 改成原样返回，契约与单测同时变红；恢复后 sha256 一致。

**证据：** 探测稿渲染后 `javascript:` / `vbscript:` / `data:` / `file:` 的目标全部变成 `#`，`https://…` / `mailto:` / `./a.md` 原样保留；181 篇语料新旧二进制逐字节对比 **0 篇变化**（语料里没有这些协议，不构成回归）；954 passed，覆盖率 79.26% → 79.29%。

### 行内元素之间的空格被后台删掉：文字粘在一起

**现象：** 「行内代码紧跟粗体」这种两个行内元素紧挨着写的句子，线上成品读成 `step_yulan调用它`；列表里的「正文紧跟行内代码、行内代码紧跟粗体」读成 `列表里a b 相邻`——连正文与元素之间的空格也一起丢了。把仓库里 181 篇可渲染文档全跑一遍，116 篇共 1753 处「夹在两个行内元素之间的纯空白文本节点」。

**根因：** 公众号后台的真实规则不是「删掉所有空白」，而是「文本节点里还有正文 → 空格转成 `&nbsp;` 留下；整段只有空白 → 节点直接删掉」。证据取自线上成品：`没有&nbsp;</span><span …><span leaf="">before</span></span>`——元素两侧的空格都被转成 `&nbsp;` 并单独成 span；而代码块里 `</span> <span>` 这种独立空白节点全部消失（`</span> <span` 计数为 0）。`inline_md()` 把空格原样 `s.push(ch)`，两个元素相邻时那个空格就成了独立空白节点。

**修复：** `inline_md()` 里「上一字符是 `>`（刚从元素里出来）且后面紧跟另一个元素」的空白落成 `&nbsp;`（`starts_inline_element()` 做前瞻）；正文与元素之间的空格保持裸空格——那是正常断行点，后台会替我们转成 `&nbsp;`。模板里手拼的四处一并改：`render_tip` 的 emoji 与正文、`compact-links` 的列间、术语表的表头与值，以及代码块窗口的三个圆点（`display:inline-block` 元素之间的空白会真的撑出缝隙，本地预览有缝、线上无缝，两边不一致）。顺带修 `:::tip` 的正文没走 `body_html()`——卡里的反引号会原样显示。

**防复发：** 单测 `whitespace_after_an_inline_element_is_escaped`（`</span>&nbsp;<strong` 必须出现，`</strong> 后面` 的裸空格不许被顺手改掉）；进程级契约 `no_blank_text_node_between_inline_elements` 用 `blank_between_inline_tags()` 全文扫「`</span>` / `</strong>` / `</em>` / `</code>` / `</del>` / `</a>` 后跟空白再跟行内开标签」，一处都不许有；契约里的 `drop_blank_text_nodes()` 也按真实规则修正（只有整段都是空白的节点才删，节点里还有正文时其前后的空白要保留）。

**证据：** `src/markdown/inline.rs`（空白分支 + `starts_inline_element()`）、`src/illustrate.rs`（tip 与三个圆点）、`src/markdown/blocks.rs`（compact-links、tip 改走 `body_html`）、`src/markdown/plain.rs`（术语表）、`tests/render_syntax_contract.rs`。受控变异：把条件改成 `&& false` → 单测与契约同时变红；恢复后 `shasum -a256 -c` 一致、951 passed、覆盖率 79.26%。语料新旧二进制对比：181 篇里 42 篇读者文本有变化，**全部是「补回原本被删掉的空格」**（`2026-08-10X 推文` → `2026-08-10 X 推文`），0 篇内容变化、0 篇变短。

### 正文里的一句 `<div>` 能吃掉半篇文章：用户文本必须转义

**现象：** 一篇覆盖各语法位置的探测稿（标题、正文、粗体、行内代码、链接文字、列表、引用、表格各写一处 `<div>` 和 `&`），成品 HTML 里全是裸标签。用浏览器解析成品，只读得到「标题里的」四个字——标题里那个 `<div>` 开出一个真 div，把后面的整篇内容装了进去。同一轮还查出三处**属性**注入：`:::figure` 的 `image: /a.png" onerror="alert(1)` 直接截断 `src`，`:::book-info` 的 `cover:`、`:::photo-grid` 的图片地址同病。

**根因：** `inline_md()` 的兜底分支 `s.push(chars[i])` 把正文原样写进 HTML；`blocks.rs` 的 `render_book_info` / `render_callout` / `render_figure` / `render_cover` / `render_photo_grid` 和 `illustrate.rs` 的 quote-card / divider / concept-card / emotion-card / timeline / comparison / tip 也都直接插值 props 与正文。此前只有行内代码、链接目标、图片 `alt` 做了转义——等于「看得见的那一半」修了，「看不见的那一半」没修。CommonMark 默认透传 HTML，但公众号不支持自定义标签，透传等于丢内容。

**修复：** `inline_md` 兜底分支转义 `<` 与 `>`；`&` 只在**不是**合法字符引用时转义（`&nbsp;` / `&#160;` / `&#x1F600;` 透传——作者写它是想让人看到空格，转义成 `&amp;nbsp;` 会让读者看到七个字面字符；这不构成注入面，解析器不会把解码出来的 `<` 再当成标签起始）；`blocks.rs` / `illustrate.rs` 的每个 props 值与插画字符串在进入 `format!` 之前 `html_escape` / `esc`。

**防复发：** 新增 `tests/escape_contract.rs` 两条进程级契约——① 九个语法位置各写 `<div>`，成品里不许出现 `<(div|b|i|script)`，且反转义后的可见文本要一字不差；② 卡片属性里带 `<div>` 与 `" onerror="`，成品里不许出现 `onerror="`（转义后只剩 `&quot;`）。受控变异：把 `'<' => "&lt;"` 改回裸 `<`、去掉 figure 的 `html_escape(image)` → 两条契约同时变红；恢复后 `shasum -a256 -c` 一致、全量转绿。判据一句话：**文本节点和属性是两条路，转义必须在进入 `format!` 之前完成，不能「先拼好再补」。**

**证据：** `src/markdown/inline.rs`（转义分支 + `starts_char_ref()` + 3 条单测）、`src/markdown/blocks.rs`（5 处 props 转义）、`src/illustrate.rs`（7 处插画字符串转义）。512 篇语料新旧对比：35 篇的可见文本变了，**全部是「旧版吞掉的内容被复原」**（例：`.agents/skills/lark-mail/SKILL.md` 里的 `Scans HTML <img src> local paths` 以前显示成 `Scans HTML  local paths`），没有一篇变短；`ready/` 下的真实成品文章 0 处变化。全量 945 → 949 passed，覆盖率 79.21% → 79.25%。

### 报错里建议的命令必须真的能修好它：`--render` 曾是空操作

**现象：** `stale_render` 明确让人「add `--render`」，用户照着做了一遍，推上去的仍是旧 HTML——盘上那份 `.html` 里的 `white-space:pre-wrap` 一个字都没变。报错说得笃定，用户按提示操作，结果原地打转，且这次没有任何新的错误信息提示他方向错了。

**根因：** 「要不要重渲」的判断写在 `if !draft_json.exists()` 里面，`--render` 只是这个分支的执行条件，不是独立意图。而 `stale_render` 的触发前提恰恰是 **`draft.json` 存在 + 产物过期**——也就是说，建议的命令在它唯一被建议的场景里恒为空操作。这是「文案承诺了一个实现没提供的能力」：错误提示与实际行为各自成立，只是对不上，而且两处都没有测试把它们绑在一起。更麻烦的是这段判断在 AppSecret 与 cookie 两条路径各写了一份，两边漏的是同一条。

**修复：** 把判断抽成 `push::render_gate(draft_exists, auto_render)`——`(_, true) → Render`，只要用户明确要重渲就无条件重渲，不看产物新旧；两条路径共用这一份，去掉「各写一遍、一起错」的机会。`stale_render` 的 `next_step` 同时改成 `moonpub push <article.md> --render`：报错在 `push` 里发生，就从 `push` 的命令重来，少一次「先 render 再手动重跑」的往返。

**防复发：** 真值表单测 `explicit_render_always_wins_over_an_existing_draft` 逐一锁住四种组合，第一条就是 `(draft 存在, --render)` → `Render` 并写明「否则报错的建议是假的」。这类「提示与实现漂移」值得单独立一条：**凡是错误文案里出现的命令或开关，都要有一条测试证明它在报错的那个场景里真的有效**，否则它是误导，比不提示更贵。

**证据：** 复现用一份 `white-space:pre-wrap` 的旧 HTML 加一个存在的 `draft.json`，`push --render` 后产物变成 `white-space:normal`，再跑一次不带 `--render` 直接放行到凭据检查（`missing env var: WECHAT_APPID`），说明闸门确实是「拦过期、放新鲜」。一篇正文写着 `white-space:pre-wrap` 的文章渲染后同样放行，证明收窄后的判据不会误伤。全量 972 passed。

### 产物存在不等于产物是新的：`push` 一直在推上一版 HTML

**现象：** 渲染器修完、`v0.4.19` 发出去、本机也重装了，用户再推一篇文章，线上排版依旧是旧的。查他的工作区：7 个已渲染 HTML 里 **6 个仍带 `white-space:pre-wrap`**，也就是全都出自旧二进制。修复没漏，只是**从来没有被用上**。

**根因：** `push` 只在 `<slug>.draft.json` **不存在**时才渲染；文件一旦存在，就直接复用磁盘上的 `.html`，既不看 Markdown 有没有改过，也不认这份 HTML 是哪个二进制写的。「渲染器修好了」和「产物更新了」是两件事，中间没有任何东西把它们连起来——而用户看到的永远是产物。这和前面那个「空主题名让 render 整条失败、盘上 HTML 从不更新」是同一个失效模式的两个入口：**只要产物是旧的，源码怎么修都没用**。

**修复：** 两条推送路径（AppSecret 与 cookie 会话）共用一个 `render::ensure_render_is_fresh()`，在**任何网络请求之前**执行。两条判据任一命中就报 `stale_render`：①产物的 `style` 属性里带 `white-space:pre*`——当前渲染器（`#228` 起）每行显式写 `normal`，绝不会输出这个值，出现即旧二进制遗留；判据只看属性，正文或代码里提到这个字符串不算（否则一篇讲 CSS 的文章会被永久拦住）；②Markdown 的 mtime 晚于 HTML——改了源没重渲。`git checkout` 或复制文件也会让 mtime 变新，误报的代价只是多跑一次 `--render`，比静默推旧内容便宜得多。**`preview` 接的是同一道闸**：打开浏览器之前就校验，否则作者会拿上一版的排版做判断，然后去改本来正确的代码——同一个失效模式，只是伤的是判断而不是读者。**`update-draft` 也接同一道闸**，且排在换 token 之前、但在 cookie 专属检查之后：它的用途正是把「更新后的 HTML」推到已有草稿，跳过检查伤得更直接；而 cookie 用户本来就走不通这条命令，专属提示要先给，免得他白重渲一次再撞同一堵墙。三种产物的消费入口（push / preview / update-draft）逐个排查后，这就是最后一个漏点；`ship` 是先 render 再 push、`export` 读的是 Markdown，都不构成同类风险。

**防复发：** 四条单测锁住闸门本身：旧签名必须报错且提示 `/--render/`、HTML 比源旧必须报 `Markdown is newer`（用 `File::set_modified` 把时间拨回一分钟，不依赖文件系统精度）、产物新鲜时必须放行（否则每次推送都要 `--render`，闸就白设）、正文里提到 `white-space:pre` 的文章不能被误判（判据只看 `style` 属性）。`preview` 另加两条：旧签名与源更新都必须在打开浏览器之前失败。`update-draft` 另加两条：旧产物必须在任何凭据/网络工作之前报 `stale_render`（测试里故意不写任何微信凭据，一旦门禁排在联网之后就会先报缺凭据而暴露），新鲜产物必须越过闸门（否则这条命令永远推不出去）。另外新增 `ErrorCode::StaleRender`（`stale_render`）并接进 `help errors`，让 `classify()` 的穷尽性测试与注册表一致性测试一起盯着它。

**证据：** `src/push.rs` 与 `src/push_browser.rs` 在 `draft_json` 存在分支调用 `ensure_render_is_fresh`；`src/render.rs` 实现检查；`src/protocol/error.rs` 新增错误码。真实场景三连测：旧签名 → 拦、`touch` 源文件 → 拦、`touch` 产物 → 放行（随后才报缺 `WECHAT_APPID`，说明闸门确实在联网之前）。用户工作区 6 篇历史产物按 0.4.19 重渲后 `white-space:pre` 与 `</span>&nbsp;<span` **全部归零**。全量 967 → 974 passed。

**2026-11-30 补：上面那两条判据是「推断」，不是「事实」。** `white-space:pre*` 只认**那一个**旧 bug 的签名，新 bug 不长这个样子就查不出来；mtime 更是随手就会说谎——`git checkout`、`cp`、解压都会让源文件比产物「新」或「旧」，跟内容毫无关系。这条防线真正的缺口是：**没有任何地方记录过「这份 HTML 是谁渲染的」**。现在 `render` 会写 `<slug>.render.json`（`src/provenance.rs`）：Markdown 的 blake3、HTML 的 blake3、渲染它的 moonpub 版本，三个指纹互相独立。`ensure_render_is_fresh` 先看记录——源指纹变了才硬拦（推上去必然是旧内容），产物被手改 / 换版本渲染只提示；没有记录才回落到上面两条旧推断，`preflight` 也会把「无记录」标成 warning 而不是假装通过。实测对照最能说明差别：同一份「改了正文但 mtime 被拨得更旧」的包，删掉记录时 `preview` 报 `ready`（照旧会推旧内容），带上记录立刻 `stale_render` 并印出前后两个哈希前缀。教训：**用副作用推断状态，永远只能覆盖你想到的那几种副作用；要判断「这个产物是谁写的」，就在写的时候记下来。**

### `&nbsp;` 不是免死金牌：判据是「节点里有没有可见字符」

**现象：** 上一条按「每个空格都写成 `&nbsp;`」修完、发出去之后，线上代码块**仍然**粘成 `letSome` / `ifmeta`，只是形态从「整行粘住」退化成「只剩跨 token 的空格丢」。用户提供的判断成了决定性线索：后台删的不是"空格字符"，而是"只含空白的文本节点"。

**根因：** 上一轮的修法把空格换成了 `&nbsp;`，但**位置没变**——`<span>let</span>&nbsp;<span>Some</span>` 里那个 `&nbsp;` 仍然是一个独立文本节点。它解码后是 U+00A0，在某些空白判定口径下（不只是 ASCII 的 `<= ' '`）依旧算空白，于是整段被删。**换成 `&nbsp;` 只改变了字符，没有改变节点结构。** 判据必须是「这个文本节点 trim 之后还剩不剩可见字符」，而不是「我用了哪个实体」。

**修复：** `xcode_highlight` 末尾统一走 `absorb_blank_nodes()`，把空白**搬进**相邻 token 的 `<span>` 内部：`</span>&nbsp;` → `&nbsp;</span>`，节点变成 `let\xa0`，trim 后还有 `let`，就不再是"纯空白节点"。三个边界单独处理：①行首缩进只有紧跟 token 时才搬进该 span，否则补 `&#8203;` 锚点——盲目搬会把「缩进后的 `--limit`」变成「`--` 后再补两个空格」；②空行补 `&#8203;&nbsp;`，否则整行只有一个空白节点，被删后塌成 0 高；③词间空白一律搬进前一个 token，不新开节点。

**防复发：** ①单测 `code_lines_never_leave_a_blank_text_node` 逐行解码实体后断言「不是纯空白」；②`word_spaces_survive_wechat_blank_node_deletion` **模拟后台动作**——把所有纯空白文本节点清空（保留标签），再断言 `let Some` / `if meta` / `else {` / 四空格缩进仍在。判据一句话：**别问「我用没用 `&nbsp;`」，问「这个节点里有没有能被看见的字」。** 上一轮的测试只检查 `</span> <span` 不存在，而 `</span>&nbsp;<span` 恰好绕过了它——**测试盯着错误特征时，改法只要换个特征就能骗过测试**。

**证据：** 16 行回归样例（`let Some(meta) = meta else { continue };`、8 空格缩进、行首 `--limit`、空行、中文注释）在模拟删空白节点后逐行与原码逐字一致，`letSome` / `ifmeta` 均为 0；`v0.4.19` 发布资产（sha256 `a921c9a9…`）重跑同一用例，产物 `white-space` 16 处全为 `normal`、`<pre>` 0 个、`</span>&nbsp;<span` 0 处。全量 965 → 967 passed。

### 代码块在公众号成品里连成一片：空格是字符，不是排版

**现象：** 线上文章（2026-11-18 22:20 发布）里代码块不再竖排，而是**整行粘住**：`npx tsx simple-indexer.ts` 显示成 `npxtsxsimple-indexer.ts`，`Found 20 signatures` 显示成 `Found20signatures`，`--limit 40` 显示成 `--limit40`。缩进还在（行首是 `&nbsp;`），词与词之间的空格却全没了，命令没法直接复制执行。顺带说明：那篇成品的样式串里仍有 `white-space:pre-wrap`，说明它是用 `v0.4.15` 旧二进制发的（`#217` 还没进用户手里的版本）；但即使换上 `#217` 的代码，词间空格照样会丢——两层是两个坑。

**根因：** 上一轮删掉 `white-space:pre-wrap`、改成「一行一个 `<p>` + 缩进用 `&nbsp;`」，但**词间空格仍留着一个裸 ASCII 空格**（`xcode_highlight` 里 `out.push(' ')`，当时的理由是"给浏览器留个断行点"）。公众号后台会把「只含空白字符的文本节点」整段删掉：直接查线上成品 HTML，`</span> <span` 出现 **0** 次、`&nbsp;` 出现 **428** 次——裸空格全灭、`&nbsp;` 全活。而代码高亮给每个 token 都包了独立 `<span>`，于是每一处词间空格都是「跨元素」的空格。同一个文本节点内部的空格不会被删（正文里 `课程的索引器 demo`、`20 条签名` 完好无损），所以这个坑只在代码块里显形。

**修复：** `xcode_highlight` 的空格分支删掉「留一个真实空格」那条路，**每个空格都写成 `&nbsp;`**，行首缩进与词间间隔同一套。代价是代码行没有软换行点，超宽行只能由 `overflow-wrap:break-word` 从容器边缘折断（`section` 上有 `overflow:hidden`，不折断就会被裁掉）。顺带修掉同函数里另一处一直静默的错误：兜底分支 `out.push(c)` 不转义标点，代码块里讲 HTML 时 `<div>` 会变成真标签被浏览器吞掉、`</T>` 会被当成结束标签把后面内容一起吃掉——标点现在走 `&lt;` / `&gt;` / `&amp;` / `&quot;`。

**防复发：** ①单测 `code_block_spaces_survive_whitespace_stripping`：成品里 `</span> <span` 一处都不许有，且把「只含空白的文本节点」删掉之后，四空格缩进 + `pure Rust` 仍要读得出来；②进程级契约 `code_block_words_survive_blank_node_stripping` 用 `drop_blank_text_nodes()` 把后台的删法模拟进测试，命令块删完仍要读成 `npx tsx simple-indexer.ts \`、第二行的两空格缩进与 `--limit 40 --reset` 也都要在；③单测 `code_block_escapes_markup_so_examples_survive`：`<div>` / `</div>` 不许漏成真标签。判据一句话：**空格必须是字符，不能是排版**——「我留个空格让它能断行」这种想法，在任何会重新序列化 DOM 的上游链路上都不成立。

**证据：** `src/illustrate.rs`（空格分支 + 标点转义 + 3 条单测）、`tests/render_syntax_contract.rs`（`drop_blank_text_nodes()` + 新契约）、`tests/directive_body_contract.rs`（`visible_text()` 现在认 `&nbsp;`）。真实文章 `2026-11-12-solana-indexer-lab.md`（17 个代码块 / 110 行）用新二进制渲染后逐行与源码比对：不一致 **0** 行、裸 `<` 泄漏 **0** 处。全量 943 → 945 passed，覆盖率 79.18% → 79.21%。

### 代码块在公众号后台竖着倒下来：`white-space` 是排版，不是结构

**现象：** 本地预览里代码块好好的，推送到公众号后台却变成「一个 token 一行」——`const` / `opts` / `:` / `any` / `=` / `{` / `limit` / `:` 竖着排下来，整块代码像倒下来的多米诺。代码块是顶格正文，外面没有任何 `:::` 包裹，所以不是卡片渲染的问题。

**根因：** 代码行靠 `white-space:pre-wrap` 保住空格与缩进。换行本来已经由「一行一个 `<p>`」保证，`pre-wrap` 多此一举，而且它还会把 HTML **源码里的每个换行**都当成真实断行。公众号后台的编辑器会把我们贴进去（或推送进去）的 HTML 重新序列化一遍——在元素之间插入换行——那些换行落进 `pre-wrap` 的元素里就变成可见的断行，于是每个 `<span>` 前面都多一行。本地看没问题，因为本地 html 是我们自己写出来的，元素之间没有换行。

**修复：** 代码行的排版改由「结构 + 显式编码」两件事负责，一点不碰 `white-space`：换行仍是一行一个 `<p>`；缩进与多空格全部落成 `&nbsp;`（`xcode_highlight` 的空格分支本来就在做，只是以前每段空格留了一个真实空格给浏览器当断行点）；制表符在渲染前换成 4 个硬空格（以前靠 `pre-wrap` 保留，现在必须自己来）；样式串里的 `white-space:pre-wrap` 直接删掉。`word-break:normal;overflow-wrap:break-word` 保留，长行仍在需要时断。

**防复发：** 判据一句话：**排版信息要么由结构给，要么显式编码，不能寄望上游保留某个 CSS 属性**——我们无法控制微信编辑器怎么序列化 HTML，能控制的只有「即使所有样式被改写，这行字仍然是对的」。测试锁在 `illustrate::tests`：成品里不许出现 `white-space`（出现就说明又被寄望了）、4/8 空格缩进必须是 `&nbsp;`、制表符不许漏进成品。同时把「这是不是代码块」的判据从 `white-space:pre-wrap` 换成 `font-family:Menlo`——用一个即将被删掉的属性当测试标记，删它的时候所有测试都会空转。

**证据：** `src/illustrate.rs`（`render_code_block` 删掉 `white-space:pre-wrap`、制表符换 4 空格 + 2 条新单测）；`plain.rs` / `blocks.rs` / `tests/directive_body_contract.rs` 里的代码块标记换成 `font-family:Menlo`。验证：全量 940 → 943 passed，覆盖率 79.13% → 79.18%。视觉零变化的证据用了两条：①同一篇文章改动前后各渲染一次，两版 html 去掉 `white-space:pre-wrap;` 声明后**逐字节相同**；②两版在无头 Chrome 里以 420px 宽截图，**两张截图的 sha256 相同**。语料回归 512 篇：415 篇仅差这条样式声明，1 篇（带制表符缩进的 JSON 示例）是制表符换成 `&nbsp;`，其余 96 篇无变化——没有任何内容差异。

> 当晚补记：这一条只修了「竖排」，词间空格当时还是裸空格，于是线上出现「连成一片」，见上一条。两条必须一起满足。

**文章角度：** 「样式应该是锦上添花，不应该是承载结构的那根梁」。一旦某个排版信息只存在于某个 CSS 属性里，你就把它交给了别人保管：浏览器、微信编辑器、任何一次 HTML 重新序列化都能没收它。代码块这种「空格就是语义」的地方，尤其要把信息写进字符本身。

### `:::` 块的正文也是 Markdown：代码块在卡片里被煮成一坨行内 span

**现象：** 把一段代码示例放进 `:::card` / `:::callout` / `:::intro`，成品里根本没有代码块：出现三个**空的行内代码 span**（围栏那两个 ```` ``` ```` 各自变成一个空 span），语言标记 `ts` 和整段代码挤进同一个 `family:monospace` 的 `<span>` 里，换行与缩进全靠浏览器猜。同一个根因还吃了两处：`:::intro` 里用一个**空行**分开的两段，被压成一行（`ready/gzh-tools-roundup-2026.md` 那篇真实文章第一段就是），而 `parse_blocks()` 用 `find("\n:::")` 扫原始字符串，代码块里教 `:::callout` 怎么写的那一行会被当成真指令，从半路把代码块切开——仓库自己的 `README.md` / `README_zh.md` / `docs/USER_GUIDE.md` 的模板示例都因此被渲染成了真卡片，围栏散架。

**根因：** `src/markdown/blocks.rs` 里所有「正文」类渲染器（`render_intro` / `render_callout` / `render_summary` / `render_letter_card` / `render_scene_card` / `render_closing_card` / `render_pull_quote` / `render_generic_fence`）一律 `inline_md(body)`：一整段**块级**正文被当成一串**行内**文本。行内渲染器只认得反引号、星号、链接，于是围栏退化成行内代码，块级语法全部原样漏出；HTML 里 `\n` 只是空白，两段自然合成一行。`parse_blocks()` 则是**字符串扫描**，完全不知道有这个语言里有「代码围栏」这回事——它跟上一轮修的 `~~~` 是同一个病：同一种语法，只有一处认。

**修复：** `blocks.rs` 新增 `body_html()`：正文先用 `plain::body_needs_blocks()`（与引用块共用同一份判据）判断，出现围栏/列表/标题/表格/引用/空行就交回 `render_markdown_segment()`，只有纯文字正文才走原来的 `inline_md`——视觉不变，`:::summary` 不会因为这次修复整体换排版。正文变成块级后外壳跟着换：`body_wrapper()` 在块级时出 `<section>`、纯文字时出 `<p>`（块级元素嵌在 `<p>` 里会被浏览器提前闭合，微信端再多拆一层）。`parse_blocks()` 改成**按行扫描 + 跟围栏状态**：`fence_open()` / `fence_closes()` 从 `plain` 开放给兄弟模块，代码块里的 `:::` 与块正文里的 `:::` 都不再被当成指令/收尾；收尾只认整行围墙（允许尾部空白与多余冒号），`::: 后面随便写` 不是收尾。

**防复发：** 两条判据：①**块里的正文还是 Markdown**——凡是"某个块的正文"（`>` 引用、`:::` 指令、将来的任何容器）都必须问一句「块级语法谁接住」，答不上就说明还差一个 `render_markdown_segment`；②**结构判定不许直接扫字符串**——`find("\n:::")` 不知道围栏、不知道行内代码、不知道转义，凡是「某一行是否有语法意义」的问题都得逐行走状态机。测试锁在两个层次：`blocks.rs` 三条单测（五种 `:::` 块里的代码块必须是代码块、块级正文不许套 `<p>`、纯文字正文保持原排版——最后一条是反向保险，防止为了修 bug 把所有卡片都改掉），`parser.rs` 三条单测（围栏里的 `:::` 不切文档、块正文里的围栏保留、`:::` 后带文字不算收尾），`tests/directive_body_contract.rs` 四条真实二进制契约。受控变异两组：`body_html` 退回 `inline_md` → 4 条红（单元 + 进程两层）；围栏状态失效 → 3 条红。

**证据：** `src/markdown/blocks.rs`（`body_html` / `body_wrapper` + 3 新单测）、`src/markdown/parser.rs`（重写 `parse_blocks`，行扫描 + 围栏状态 + 3 新单测）、`src/markdown/plain.rs`（`fence_open` / `fence_closes` 开放为 `pub(super)`，`quote_body_needs_blocks` 改名 `body_needs_blocks` 供两处共用）、新增 `tests/directive_body_contract.rs` 4 条进程级契约。真实二进制复测：`:::card` 里的 ```ts 现在是一行一个等宽 `<p>`、可见文本里没有 `ts`；带 `:::` 的示例代码三行全在；`:::summary` 里的代码块外壳是 `<section>`。改动前后两个二进制各渲染 512 篇真实文档，6 篇变化，全部属正确修复：README / README_zh / USER_GUIDE / LAYOUT_RECIPES_ZH / MOONPUB_INTRO_ARTICLE_ZH 是「围栏里的 `:::` 示例不再被执行」，`ready/gzh-tools-roundup-2026.md` 是「`:::intro` 里空行分开的两段不再压成一行」。全量 930 → 940 passed，覆盖率 78.85% → 79.13%。

**文章角度：** 「容器的正文也是文档」。我们花了好几轮给顶层正文补块级解析器，却忘了每个容器（引用、卡片、指令）都会长出一个自己的小正文——容器不只负责配色和内边距，它还得决定正文由谁解析。谁忘了这一条，谁就会在每个容器里养出第二套半残的 Markdown。

### 同一个文件，两种写法：工具印出来的路径粘不回自己的命令

**现象：** 在一个临时工作区里走新手路径，`moonpub new 测试文章` 印的是：

```
created
  /private/tmp/pathtest/Articles/drafts/测试文章.md
next: moonpub render /private/tmp/pathtest/Articles/drafts/测试文章.md
```

紧接着 `moonpub status` 印的是 `Articles/drafts/测试文章.md`。同一个文件，上一秒是这个字符串、下一秒是那个字符串。`render` / `check` / `preview` / `preflight` / `push` 全都跟着第一套走（`check` 连 `next:` 都是绝对路径），只有 `status` / `workspace` 走第二套——于是 `status --json` 的 `next_command` 是可粘的相对路径，`check --json` 的 `next_command` 是绝对路径，同一条命令的两个入口给出两个字符串。额外的坑在 macOS 上：绝对路径要过符号链接规范化，用户敲的是 `/tmp/x`，工具印的是 `/private/tmp/x`，两边字符串永远不相等，`diff`、`grep`、目视比对全部失效。

**根因：** 打印是**分散的**——每条命令各自把 `PathBuf` 交给 `.display()`，没有一处负责「同一个文件只许一种写法」。绝对路径能被印出来，只是因为工作区根恰好是绝对路径（`current_dir()` 的结果）；而 `status` 之所以印相对形式，是因为它手里只有文件名、临时拼了前缀，并不是有意统一口径。两套写法都是「顺手」的产物，没有一处是「决定」。

**修复：** 新增 `src/human_path.rs::display_path(root, path)` 作为唯一出口：路径落在工作区里就印**工作区相对形式**（`Articles/drafts/x.md`，与 `status` 列表逐字相同），落在工作区外就原样印绝对路径（用户显式指定别处的文章是合法用法，裁成一串 `../../` 只会更难核对），工作区根自己不会被印成空字符串，`/tmp/demo2` 也不会被误当成 `/tmp/demo` 的子路径（`strip_prefix` 按路径分量比，不是按字符串前缀）。分隔符统一成 `/`：`Path::display` 在 Windows 上印反斜杠，同一条命令在两边长得不一样，而它其实两边都能跑。`new` / `render` / `check`（文本与 JSON）/ `preview`（文本与 JSON）/ `preflight`（文本与 JSON）/ `push` 的 `moved to` / `cover` / `humanize` 全部改为经它打印——判断逻辑一个都没动，只把 `root` 传到打印点。

**防复发：** 判据是两句话：①**工具印出来的 token 必须能原样作为它自己的参数**（`new` 印出的路径直接粘给 `check`）；②**同一个文件在任何命令、任何模式下只许出现一种写法**（文本、JSON、清单、`next:` 引导共用一套）。测试锁在进程边界上（`tests/workspace_path_contract.rs`）：`new` 的路径不带工作区前缀且能跑通 `check`；`render` / `check` / `status` / `preflight` 对同一篇文章印同一个字符串；`status` 的 `next:` 拆成 argv 能跑通且跑完还是同一字符串；工作区外的路径保持绝对。受控变异是把 `display_path` 改成恒返回 `path.display()`——单元、模块级、进程级三层同时变红（12 个），说明这条口径不是靠某一个测试撑着的。

**证据：** `src/human_path.rs`（`display_path` + 6 个边界单测）、`src/draft.rs` / `src/render.rs` / `src/bundle.rs`（`report(root)`、`next_step(root)`）/ `src/preview.rs`（`next_step_after_preview(root, …)`）/ `src/push.rs` / `src/app_article_commands.rs` / `src/protocol/check.rs`（`check_json` / `preflight_text` / `preflight_json` / `preview_json` 增 `root`）、新增 `tests/workspace_path_contract.rs` 4 条真实二进制契约。真实二进制复测：`new` → `status` → `check` 三处对同一文件印同一个 `Articles/drafts/测试文章.md`，`check --json` / `preview --json` / `status --json` 的路径与 `next_command` 全部一致。改动前后两个二进制各渲染 512 篇真实文档（仓库全部 `.md`），html 逐字节零差异——本次不改渲染，只改打印。全量 920 → 930 passed。

**文章角度：** 「打印路径」看着像 formatting，其实是一份接口契约：用户复制粘贴的那一串字符，就是工具之间的握手协议。同一个东西给两种写法，用户就要多做一次心算——而新手的心算额度是零。

### 「推到哪儿了」只能看盘上的 `.media_id`，状态日志不是进度

**现象：** 一篇文章推到了微信草稿箱（`Articles/drafts/x.media_id` 里有 id），`moonpub status` 却把它显示成 `[rendered]`，和「只渲染过、还没推」一模一样；`moonpub preview` 看完本地预览，`next:` 还是 `moonpub push … --render`。用户想改错字得先 `update-draft`，那个 id 是工具生成的，屏幕上没有第二处能给出它，只能去 `cat` 一个隐藏文件。

**根因：** 三层叠在一起。①`status` 的 `drafts` 阶段根本不读 `.media_id`（只有 `ready` / `published` 拿它当状态回退）；②`read_bundle_media_id` 与 `bundle` 的判断各自存在，前者还被 `Result` 包着，看起来「只在需要时读」；③`preview` 的下一步是**写死**的字符串，`--json` 版更是自己又拼了一遍 `push`。真正的原因是状态来源选错了：`.moonpub/status.jsonl` 是**追加**日志——`push` 写一条 `ready + media_id`，用户改错字再 `render` 又追加一条 `rendered + 空`。只看最新一条，就等于把「已经推送过」这件事主动忘掉。而 `.media_id` 是**文件**，它是唯一不会因为「后来又跑了一条别的命令」而失真的记录。

**修复：** `StatusFileEntry` 增 `media_id`，所有阶段都从 `<slug>.media_id` 读；读取收成 `crate::bundle::read_media_id()`，`status`、`preview`、`bundle` 三处共用。文本清单在状态标注后面多印 `media_id: <id>`，位置仍在路径之后，保住「第一个空白前的 token 是合法参数」。`next_action()` 的阶梯补齐第四段，与 `ArticleBundle::next_step()` 逐段对齐：没 html → `render`；有 html 没 media_id → `check`；有 media_id → `preview`。`preview` 的文本版和 `--json` 版共用 `next_step_after_preview()`，已推送时给出 `update-draft` 而不是 `push`。JSON 的文件项收成同一个 `file_json()`，`status` 与 `workspace` 不再各写一遍。

**防复发：** 「这个包推到哪儿了」是**文件状态**，不是**操作历史**；任何用追加日志回答它的地方都会在「push 后又跑了别的命令」时失真。判据写进 `AGENTS.md`：`status` / `preview` / `check` 一律读盘，禁止读日志。第二层是「有没有 id」与「id 是什么」必须同一口径：`exists()` 会把一个空文件算成「已推送」，而 `fs::write` 中途失败正好会留下空文件——空串传给 `delete-draft ""` 报的错跟真实原因毫无关系，所以 `read_media_id()` 用「trim 后非空」。第三层是**同一条命令的文本和 JSON 必须共用判断**：`preview --json` 自己拼字符串那次，人看到 `update-draft`、脚本拿到 `push`，而脚本是自动化的那一端，错了没人会察觉。已推送时禁止再建议 `push`：`push` 不是更新，它新建草稿、删掉旧的、换掉 `media_id`，用户抄走的 id 和后台草稿链接一起失效。

**证据：** `src/bundle.rs` 的 `read_media_id_file()` / `read_media_id()` / `ArticleBundle::media_id()`；`src/status.rs` 的 `StatusFileEntry::media_id` 与补齐四段的 `next_action()`；`src/preview.rs` 的 `PreviewNext` / `next_step_after_preview()`；`src/protocol/workspace.rs` 的 `file_json()` / `stage_json()`。测试：3 个新单测（已推送草稿必须打印 id 且下一步是 `preview`、空 `.media_id` 不算已推送、`preview` 已推送时指向 `update-draft`）+ 新增 `tests/status_contract.rs` 5 个真实二进制契约（文本给 id、JSON 给 id、空文件不算、`preview` 文本指向 `update-draft`、`preview` 文本与 `--json` 的 `next_command` 必须逐字相同）。受控变异三处各自精准命中：`status` 不读 media_id → 2 契约 + 1 单测变红；`next_action` 不看 media_id → 2 契约 + 1 单测变红（空 id 那条仍然绿，说明它没依赖这条分支）；`preview` 永远建议 `push` → 1 契约 + 1 单测变红；`preview --json` 恢复自己拼 `push` → 只有「文本与 JSON 一致」那条变红。恢复后 `shasum -a 256 -c` 全部一致。

### 渲染器里"一行 = 一个块"，会把作者写的一段话拆成三段

**现象：** 文章里一段文字写了三行（中文写作最正常的样子：一句一行，写到句号换行）。成品里那三行变成三个独立段落，每段之间 1.5em 空隙——用户写的是一段话，读者看到的是三个短句。连带一个更隐蔽的后果：跨行的行内代码、加粗、链接全都被拆断，两半各看到奇数个标记，`` `intake photos --draft `` 换行接 `` photos/day1` `` 会把反引号原样印进正文。

**根因：** 块解析器把「一行」当成了「一个块」的唯一单位。段落分支收到一行就直接 `render_p(line)` 输出，没有"上一行还属于这一段吗"的概念。空行确实分段，但**非空行之间没有分段的依据**——CommonMark 里那是软换行，仍是同一段。这和列表续行是同一个病：行没有归属，被下游当成了新的块。

**修复：** 正文行攒进 `paragraph_buf`，由 `flush_paragraph()` 一次性输出；行间用 `<br>` 而不是空格连接（中文写作里换行有语义，「现象 / 原因 / 解决」写成三行，压成一句读起来像糨糊）。关键是**先拼再渲染**：`render_paragraph_lines()` 先 `join("\n")` 走行内渲染，再把 `\n` 换成 `<br>`——逐行渲染会让跨行的行内语法各看到奇数个标记。

**防复发：** 段落缓冲是最容易漏 flush 的缓冲，漏一处就是内容顺序错乱（读者能看见，但极难归因）。规则要写成「每个块级分支在自己那一行被认出来时必须先 flush」，并且区分两种 flush：围栏/分隔线/标题/图片/空行/文末用全量 `flush_blocks!()`；**表格续行、列表项、勾选项只能用 `flush_prose!()` + `end_blockquote!()`**——用全量 flush 会把刚推进去的表头/列表项提前打印，一个表格或列表被劈成多个 `<section>`（这个错误在本次修复的第一版里真的发生了，靠混排测试抓到）。测试要锁边界：三行一段必须只有一个 `<p>` 且两个 `<br>`、空行必须两段、跨行行内语法必须闭合、段落与标题/列表/表格的顺序必须正确。

**证据：** `src/markdown/plain.rs` 的 `paragraph_buf` / `flush_paragraph()` / `render_paragraph_lines()` 与 4 个新单测；`tests/render_syntax_contract.rs` 新增 2 个进程级契约；受控变异（段落分支里立刻 flush，还原"每行一段"）恰好命中 3 个测试变红（2 单测 + 1 契约），恢复后 `shasum -a 256 -c` 一致；80 篇真实文档改动前后各渲染一遍，13 篇变化，段落数显著下降（其中一篇 71 → 18）、列表项与勾选项数一字不变、可见文字 11 篇完全一致，另 2 篇各少一个反引号——正是跨行行内代码被正确闭合。

**文章角度：** 「一行」在 Markdown 里既可以是段落的全部，也可以是段落的一行。把两者当成一回事的渲染器，会让最自然的写作方式产出最不自然的结果。

### 一行没有归属的 Markdown，会被下游当成另一段话

**现象：** 文章里写 `- 输出都以 next: 收尾`，下面紧跟两行缩进的说明——中文写列表最常见的写法，一项写长了就换行。成品里那两行变成了顶格段落，还多一个段间距：列表只剩一行，剩下的文字看起来像另一段话。连带一个更隐蔽的后果：一行行内代码在换行处被切断（`intake photos --draft` 换行接 `photos/day1`），两半被打进两个段落，各自看到奇数个反引号，于是反引号原样印进读者可见的正文。

**根因：** `parse_list_item()` 只认以短横、星号或序号开头（后接一个空格）的行。缩进续行不匹配这些前缀，于是走到 `else if !list_buf.is_empty()` 那一支——列表先被 flush 收尾，这一行再继续往下走，落到段落分支。所以它不是「没被支持」，而是**被当成了另一种块**：本该属于列表项的内容，被下游认成了新段落。这类缺陷在真实语料里覆盖面很大——仓库自己的 `docs/` 就有 116 处这种写法。

**修复：** 加 `is_list_continuation(line, prev_blank)`，把缩进行拼进上一个列表项的文本；bullet、有序、勾选三条路径共用同一份判定。三个条件缺一不可：缩进至少 2 列（短横之后的内容从第 2 列开始，对齐到它才算「属于这一项」）、上一行不是空行（空行是用户明确的分段信号，跨过它继续拼就是替用户改结构）、自己不是别的块级语法（`#` / `>` / `|` / 分隔线宁可退化成正文）。判定必须排在 `parse_list_item()` **之后**，否则缩进两格的嵌套项（`- 子项`）会被上一项吃掉。

**防复发：** 为每个块级语法问一句「它的**另一种合法写法**由谁接住」。列表项有续行、标题有 setext、围栏有波浪线、表格有无边框——这些都是同一种块的次要拼写，只认主拼写就等于给下游留了一个「被当成别的块」的入口。测试要锁边界而不是锁结果：`- 项` + 两格缩进必须留在列表容器内、空行之后的缩进必须是独立段落、一格缩进不认、缩进的 `#`/`>`/`|`/分隔线不被吞、嵌套项在续行之后仍是独立项。

**证据：** `src/markdown/plain.rs` 的 `is_list_continuation()` 与 7 个新单测；`tests/render_syntax_contract.rs` 新增 2 个进程级契约（真实二进制渲染后断言续行文字在列表 `<section>` 内、空行之后的缩进段落在容器外）；受控变异（让 `is_list_continuation` 恒返回 false）恰好命中 5 个测试变红（4 单测 + 1 契约），恢复后 `shasum -a 256 -c` 一致；80 篇真实文档改动前后各渲染一遍，10 篇变化，段落数全部下降、列表项数一字不变、可见文字除一处外完全一致——那一处正好是跨行行内代码被正确闭合、两个反引号不再漏进正文。

**文章角度：** 「不支持」和「被当成别的东西」是两件事。前者用户能看见，后者用户只能看见结果不对——而后者往往来源更广，因为它是把一个块塞进了另一个块的解析路径。

### 同一种语法有两套判定时，漏掉的那一套会把代码煮成正文

**现象：** 文章里用波浪线围栏写代码示例（`~~~bash`），成品里围栏标记自己印成一段正文，围栏里的内容被当成普通 Markdown 重新排：`# 这不是标题，是注释` 变成小标题、`echo "**不该加粗**"` 变成粗体、`if [ a == b ]` 被 `==高亮==` 吃成 `<mark>` 且引号位置错乱、`- 这不是列表` 变成列表项、`| a | b |` 进了表格管道。更严重的一种：`~~~markdown` 里教「引用式链接定义」，那行 `[docs]: https://example.com/x` 被当成本文的定义抽走——代码块少一行，围栏外的同名引用还指向了「代码里的」地址。

**根因：** 同一个仓里对「什么是一段代码围栏」有三套判定：`article.rs::fence_marker` 认 ``` 与 `~~~`，`quote_body_needs_blocks` 也认两种，而真正渲染代码的两个入口（块解析器、`collect_link_refs`）只认反引号。于是 `~~~` 在「提取标题时跳过代码」这条路径上被当围栏，在「渲染」和「抽链接定义」这两条路径上被当正文。**判定分散 = 迟早有一处漏**，而漏的那处正好是产出成品的地方。

**修复：** 围栏判定收成一对函数——`fence_open()` 返回 (围墙字符, 连续长度, 语言标记)，`fence_closes()` 要求同字符、整行只有围墙字符、且长度不短于开头；块解析器、`collect_link_refs`、`quote_body_needs_blocks` 三处共用。收尾长度这条不是洁癖：`~~~` 围栏里的 `~~~~`、四反引号围栏里的三反引号都是代码内容，认成收尾会让外层提前关闭，后面的正文被整块吞进代码块。

**防复发：** 一种语法只要在仓里出现两处以上判定，就必须先合并成一个函数再谈修 bug；新增围栏字符只改那一处。测试要锁「围栏里的东西不会被另一套语法解释」而不是「围栏渲染成 `<pre>`」——前者能抓住变形，后者抓不住。单测覆盖四种围栏错配（短于开头、字符不同、围栏内出现更长波浪线、围栏内出现三反引号），契约测试用真实二进制断言可见正文里没有 `~~~`、代码原文没被改写。

**证据：** `src/markdown/plain.rs` 的 `fence_open` / `fence_closes` 与 4 个新单测；`tests/render_syntax_contract.rs` 新增 2 个进程级契约；受控变异（`fence_open` 只认反引号）恰好命中 4 个测试变红，恢复后 `shasum -a 256 -c` 一致；60 篇真实文档改动前后各渲染一遍，只有 2 篇变化，且都是「四反引号包住三反引号示例」的文档——旧版把内层三反引号当成收尾、外层提前关闭，41 段正文被吞进代码块，新版按 CommonMark 正确嵌套。

**文章角度：** 同一件事写两遍判定，就等于给自己留了一个「只在某条路径上出错」的 bug——而且最常出错的那条，正好是用户看得到的成品。

### 认不出的块级语法不是「退化成正文」，而是变形

**现象：** 文章里写 setext 标题（`社区营造` 下面一行 `====`），预览和最终草稿里标题降级成普通段落，紧跟一坨 `<mark style="…"></mark><mark style="…"></mark>==`——读者看到的是标签残渣，作者看到的是「我的标题去哪了」。

**根因：** 块解析器只认 ATX（`#`）这一半拼写，`====` 那一行没被任何块级分支接住，落进了行内渲染器；而行内渲染器支持 `==高亮==`，于是把整行 `=` 当成一对空的高亮标记 + 剩下的 `==`。**这才是真正的成本**：不支持的语法如果原样保留，用户顶多觉得"没渲染"；落到行内渲染器就会被另一套语法重新解释，输出里出现连作者都没写过的标签。同一根因族的另一个出口是 `~~~` 围栏（只认 ```），波浪线围栏里的代码会被当正文重新解析。

**修复：** 在段落分支前加一次前视：下一行若是整行 `=`（顶格或最多 3 个空格缩进），当前行按 setext 标题渲染成与 `##` 同级，并把下划线行吃掉（`is_setext_underline()` / `render_setext_heading()`）。`---` 刻意不收成标题——它在真实语料里更常是分隔线或 frontmatter 示例的边界，收进去会把「一行 `key: value` + 一条线」误升级成小标题；而它退化成「正文 + 分隔线」时读起来并不误导。`=` 没有第二重身份，所以只收它。

**防复发：** 新增任何块级语法的识别，必须同时回答「认不出来时这一行会掉到哪一层」；落进行内渲染器的块级标记（`=`、`*`、`_`、`~`、`|`）都要有「原样保留」的测试。块解析的单测必须覆盖「贴合法成立 / 空行隔开不成立 / 缩进超限不成立 / 混合符号不成立」四类边界，不能只测 happy path。渲染类修复的验收口径是**成品文件**：`tests/render_syntax_contract.rs` 用真实二进制渲染后断言 html 里有标题标签、且可见正文里一个 `=` 都不剩。

**证据：** `src/markdown/plain.rs` 的 `is_setext_underline` / `render_setext_heading` 与 6 个单测（`setext_equals_underline_becomes_a_heading_not_highlighter_debris` 等）；`tests/render_syntax_contract.rs` 两个进程级契约；60 篇真实文档（`docs/` / `output/` / `ready/` / `writing/`）改动前后用两个二进制各渲染一遍，`diff -rq` 仅状态日志不同，html 零差异——收窄到 `=` 就是为了守住这条零回归线。

**文章角度：** 「不支持」是安全的，「变形」才是危险的——解析器每多认一种语法，都要交代认不出时那一行进哪去。

### 后台配置的 ✅ 必须读落库状态，不能信点击日志

**现象：** `moonpub ship` 日志里原创 / 赞赏 / 留言全部 ✅，但微信公众号后台草稿实际"未声明 / 不开启 / 不开启留言"——所有设置都没保存上去，且连续多轮运行都误报成功。

**根因：** 四层叠加——① 步骤只验证"点击动作发出"，从不验证设置生效（弹窗遮挡时"未声明不可见"被当成已声明）；② 微信编辑器设置行同时包含"未声明"和"已声明"两个块，未选中块 `display:none` 但仍在 DOM 里，读 `textContent` 会把隐藏模板文字当成真实状态；③ 确认按钮按全局文本盲点（`cdp_click_exact_last("确定")`），会命中其它未关闭弹窗的确定（留言步骤的"确定"实际点到了原创弹窗上）；④ 配置完不保存草稿就直接关浏览器，设置只活在页面内存里。

**修复：** 全部步骤改为"状态优先 + 作用域限定 + 显式保存 + 重载复核"——原创用 `.claim__original-dialog` 容器（协议勾选在 `.original_agreement`、确定按钮在 `.weui-desktop-dialog__ft`，都不在正文 `#js_original_edit_box` 内），作者信息（可见 `input.js_author` 非空）就绪后再确认，被"作者不能为空"拦截时自动重试；赞赏在声明原创后点设置行 `.js_reward_open` 开关，在含"赞赏"的可见弹窗内点确定（原创弹窗内的赞赏区域默认 `display:none`，点那个隐藏开关无效）；留言以 `input.js_interaction_setting` 的 `checked` 为真实状态，确认限定在含"留言"的可见弹窗；新增 `step_baocun` 显式点"保存为草稿"并等保存成功提示；新增 `step_fucha` 在保存后 `location.reload()` 重载编辑器，按可见性（`#js_original_open` 可见 = 已声明、`.js_reward_open` 文本、`js_interaction_setting.checked`、`.js_claim_source_selected`）逐项复核落库状态。

**防复发：** 微信编辑器任何"状态读取"必须检查可见性（`offsetParent`，`position:fixed` 元素用 `getClientRects().length`），禁止用 `textContent` 包含匹配当状态；任何"确认"点击必须限定在具体弹窗容器内，禁止全局文本盲点；picker 类弹窗的确认按钮对 JS 合成点击（`isTrusted=false`）无响应，脚本必须只取坐标、由 CDP 发可信鼠标事件；保存前必须先关闭残留弹窗；自动化步骤的产物以"重载后的页面状态"为唯一成功标准；新增编辑器自动化步骤必须配套可见性断言的脚本测试。

**证据：** `src/publish_steps.rs` 的 `step_yuanzhuang` / `step_zanshang` / `step_liuyan` / `step_baocun` / `step_fucha` 及 `ORIGINAL_*` / `ZANSHANG_*` / `COMMENT_*` / `FUCHA_SCRIPT` 脚本测试；2026-07-26《瓦尔登湖》真实 ship（草稿 100011146）：复核输出"原创已落库 / 赞赏已落库（账户： 寻月隐君）/ 创作来源已落库（个人观点，仅供参考）/ 留言已落库"，手机预览 ret=0。

**文章角度：** "点了"和"成了"之间隔着三次验证——自动化里最贵的不是点不中，而是点错了还以为点中了。

### 复核四项全报「未保存」，紧跟着打 `✓ done`：检查被最后一行抵消

**现象：** 2026-11-25 19:31 与 19:38 连续两次 `moonpub push` 同一篇文章，`复核后台设置` 四项全部输出 `⚠ 原创未保存到后台 / ⚠ 赞赏未保存到后台 (state='未识别') / ⚠ 创作来源未保存到后台 / ⚠ 留言未保存到后台`，紧接着最后一行仍然是 `✓ done`，退出码 0。跑 `moonpub configure` 对同一份草稿立刻四项全绿，并且提示原创/赞赏/留言「无需重复操作」——说明设置**其实已经落库**，是 `push` 路径的复核读不到。

**根因：** 两层。① **复核结论被丢弃**：`run_configure_plan` 对每一步都 `step_fucha(page).await;`，`StepOutcome` 拿到就扔，`auto_configure` 无条件 `Ok("done")`，调用方再打一个 `✓`。所以「复核失败」在退出码、返回值、收尾文案里全都没有痕迹——同一个终端里前面四条 ⚠ 与最后一个 ✅ 直接矛盾，而人会记住最后那个对勾（D19 家族：检查存在，结论不参与输出）。② **复核读的是相对旧的编辑页**：`push` 先用 API 建草稿、再打开那个 appmsgid 的编辑器做设置，保存后微信会给出新的 appmsgid 并删掉旧的；此时 `location.reload()` 重载的是旧 appmsgid 的 URL。`configure` 走的是「从草稿列表点进最新一篇」，重载的一定是活的页面，所以同一份草稿它读得到。`fucha` 的加载判据 `#js_original !== null` 在旧页外壳上仍然成立，于是既没落到「复核页面未加载」那条兜底，也读不到四项状态，四项整齐地一起报空。

**修复：** 先把结论做出来、再决定文案——`run_configure_plan` 返回 `ConfigureReport { fucha: Option<StepOutcome> }`，`auto_configure` 把它原样交回，`push` / `ship` 的收尾按 `is_verified()` 分叉：通过才打 `✓ done`；不通过打 `⚠ done, but backend settings were not verified (<reason>)`，逐条点名四项、说明「可能没保存成功，也可能只是复核页没读到」，并给出唯一确定的下一步 `moonpub configure`。`configure` 自己的输出也走同一个 `summary()`。顺带把 `cdp::run` 的返回类型从 `String` 放宽成泛型 `T`，否则结构化结论只能压成字符串再解析回来。

**防复发：** ① 任何「检查」的结论必须出现在**最后一个用户会读到的位置**（退出码、返回值、收尾那行），只在中间打一行 ⚠ 等于没检查；② 成功标记（`✓`）必须由检查结论决定，不能由「流程跑完了」决定；③ 复核读的是**远端状态**，必须允许「一次读空」多读一遍，不能一次定生死（原以为 `push` 保存后 appmsgid 会变、重载跑错篇——2026-11-26 实测证伪，真因是读得太早，见下方追加）；④ 下一步文案只许给一条用户能直接跑的命令，不许写「请人工核对」。

**追加（2026-11-25 晚，第 2 层根因尚未实机确认）：** 第 ② 层的「保存后 appmsgid 会变」是按 `push` 与 `configure` 的行为差异推断出来的，本机当时没有 `WECHAT_APPID` / `WECHAT_SECRET`，无法再跑一次真推送验证，所以**没有**按这个假设去改重载逻辑——猜错就是给下一轮埋一个更难查的 bug。改的是让失败自己说清楚：`step_fucha` 增加 `expected_title` 参数（`run_configure_plan` 从 `auto_configure` 的 `draft_title` 传下来），重载后读一次 `#js_title`，若四项一起读空且标题对不上，就报 `fucha-reloaded-different-draft` 并在收尾文案里写「重载的编辑器不是刚编辑的那篇」，与「真没保存」的 `fucha-some-missing` 分开。**下一次真推送的日志就能直接判真假**：报这个码 = 假设成立，报通用码 = 假设不成立、要另找原因。三条测试锁住判定：标题不符要报新码、标题相符（含微信把空格渲染成不换行空格）不许乱指、没给期望标题时保持原行为。

**证据（2026-11-25）：** `src/publish.rs` 的 `ConfigureReport`（`is_verified` / `summary`）与四条测试 `verified_configure_report_says_plain_done` / `unverified_configure_report_never_reads_as_plain_success` / `wrong_draft_diagnosis_points_at_configure_not_at_redoing_the_settings` / `skipped_fucha_counts_as_verified_because_nothing_was_claimed`；`src/publish_steps.rs` 的 `fucha_names_the_wrong_draft_when_the_title_does_not_match` / `fucha_keeps_the_generic_reason_when_the_title_matches` / `fucha_without_expected_title_never_blames_the_wrong_draft`；全量测试 1052 → 1059。现场记录：`/tmp/push12/out.txt`（两次复现，四项全 ⚠ 后打 `✓ done`）与 `/tmp/configure12.txt`（同一草稿 100019290 四项全绿）。

**追加（2026-11-26 00:40–01:30，第 2 层根因已实机验证：上面那个假设是错的）：** 拿到凭据后连推三次同一篇（草稿 100019306 → 100019314 → 100019322 → 100019330），第 ② 层假设**被证伪**：`push` 报的始终是通用码 `fucha-some-missing`，不是 `fucha-reloaded-different-draft`——重载后的标题和刚编辑的那篇**对得上**，说明页没跑错。第二次猜测（设置区还没渲染，给 `FUCHA_SCRIPT` 加了 `ready` 字段并只认 `ready` 的读数）也被证伪：`ready` 为真、四项照样读空。

真根因是**保存后的第一次读太早**：`push` 刚刚真正改过四项设置并提交保存，紧接的那一次 `location.reload()` 读到的还是未反映提交的页面（四项整齐为空），而同一篇草稿过一会儿由 `configure` 重开就读得到、还会报「无需重复操作」。判据是「变化前后」而不是「页面本身」：`configure` 那几次几乎没改动设置，保存后读到的一直是对的；只有 `push` 这种「刚改完就保存」才会撞上。

**修复（v0.4.29 起）：** `step_fucha` 拆成 `read_fucha_once`（重载 → 等 `#js_original` → 等设置区 `ready` → 连续两次读数一致）＋外层**读空就重读一次**：四项全空时打一行「四项都读空，5 秒后重载再读一遍（保存可能刚提交）」，等 5 秒后整轮重来（含重新 `location.reload()`），拿到非空读数就用它。两轮都空才按原来的码收尾。同时新增 `fucha-settings-not-rendered`（设置区始终没渲染，明确写「不是没保存」）与 `landed_settings()`（数已落库项数，0 才触发重读）。

**实机证据（① 重读有效）：** 第 4 次推送（草稿 `100019330`）日志依次为 `▶ 复核后台设置` → `四项都读空，5 秒后重载再读一遍（保存可能刚提交）` → `✅ 原创已落库 / ✅ 赞赏已落库 (账户: 寻月隐君) / ✅ 创作来源已落库 (个人观点，仅供参考) / ✅ 留言已落库` → 收尾 `✓ done`（不再是 `done, but ...`）。测试 1059 → **1064**（`fucha_rereads_when_every_setting_reads_empty` / `fucha_never_calls_an_unrendered_panel_unpersisted` / `fucha_keeps_reading_until_the_settings_panel_shows_up` / `fucha_does_not_judge_a_half_rendered_read` / `unrendered_settings_panel_not_reported_as_unpersisted`）。

**实机证据（② 还有第二个失败模式，未修）：** 紧接着用同一份代码推第 5 次（草稿 `100019338`），那次 `push` 打开编辑器时超时（`⚠ automation: editor: Request timed out.`），草稿建成了但四项设置没做；随后两次 `moonpub configure` 都在重读后**依然四项全空**，且「创作来源」连设置元素都取不到（`创作来源 state: '(not found)'`）。这与 ① 不是同一件事：① 是「读得早、页面稍后就对」，② 是「设置区压根没渲染出来」。同一时段还出现过两次 `Request timed out`（草稿列表、编辑器），怀疑与后台短时限流／页面半加载有关，**未确认**，所以没有为它改判定逻辑，只把现象记在这里——下次再撞上，先看 `创作来源 state` 是不是 `(not found)`，若是则属本条，不是「读太早」。

**② 的反证（2026-11-26 01:47，第 6 次推送）：** 22 分钟后用**同一份二进制**推同一篇（草稿 `100019346`），编辑器没超时，四项一次全绿：`✅ 原创已落库 / ✅ 赞赏已落库 / ✅ 创作来源已落库 (个人观点，仅供参考) / ✅ 留言已落库`，复核还打出 `四项都读空，5 秒后重载再读一遍` 然后转绿，收尾 `✓ done`。所以 ② **是后台短时故障，不是稳定缺陷**——正确处置是「如实报错 + 让人再跑一次」，不是给它加自动重试：`configure` 本身就是重做四步再复核，收尾文案已经指向它。给临时故障套自动重试，真失败会一起被吞掉。

**教训（比原来那条更硬）：** ① **验证必须跑本次构建的二进制**：这一轮有 3 次「修了没用」的假象，其中一次是拿 `~/.cargo/bin/moonpub`（已安装的 0.4.28）去跑刚改的代码，输出自然一模一样——`cargo build` 之后要用 `./target/debug/moonpub`，或者先确认 `moonpub --version` 与源码版本一致；② **读不到 ≠ 不存在**：一次读空只能得出「这次没读到」，不能得出「服务端没有」；凡是「读远端状态」的检查，都要能被一次瞬时读空骗过，所以要么重读，要么把结论降级成「未确认」；③ 连续两次假设都被证伪时，别再猜机制，改成让失败多试一次——猜错的成本是埋一个更难查的 bug，重试的成本只有几秒。

**文章角度：** 「检查」不接在输出上，就只是一段会打印的日志。真正的信号是最后一行——所以最后一行必须由检查结果决定。

**追加（2026-12-14：同一条教训只修了七分之一）：** 2026-11-25 那次把「复核结论被丢弃」改成了 `ConfigureReport { fucha }`，但 `run_configure_plan` 里其余七个步骤的返回值**仍然原地丢掉**——`step_yuanzhuang(page).await;` 这类丢弃返回值的语句一共七处（`yuanzhuang` / `zanshang` / `liuyan` / `chuangzuo` / `moban` / `baocun` / `yulan`）。上面那条防复发写的是「任何检查的结论必须出现在最后一个用户会读到的位置」——规则是普遍的，落地却是局部的，只覆盖了当天撞上那一个。

**现象：** `moonpub push` / `ship` 走默认 configure 流水线（含 `yulan`）。当 `.moonpub/preview_to` 尚未配置、`WECHAT_PREVIEW_TO` 未设、页面也自动探测不到接收人时，`step_yulan` 返回 `Skipped("yulan-no-recipient")`，而 `configure_closing_line` 只看 `is_verified()`（复核有没有过）→ 收尾照样打 `✓ done`。终端给了对勾，用户手机一部都没收到。`step_yulan` 自己在日志中段打了完整的三行「解决方法」——那正是本条上文已经写明会失效的位置。

**根因：** 不是判定写错，是**结论压根没传进判定的输入**。`ConfigureReport` 只有 `fucha` 一个字段，`is_verified()` 无从知道别的步骤发生了什么。同一条流水线上有七个同类实例（D19 家族），第一次修复只覆盖了一个。

**修复：** `ConfigureReport` 加 `steps: Vec<(&'static str, StepOutcome)>`；`run_configure_plan` 每个分支只负责「做什么 + 在哪张图」并把结局交给循环末尾**唯一一处** `record()`——把「记得收集」从七个分支压成一个点；步骤名也不写在分支里，而由纯函数 `recorded_step(&ConfigureAction) -> Option<&'static str>` 从同一个变体取，于是「默认流水线到底收哪八步」不需要真 Chrome 就能被测试钉住（新增一个 action 忘了命名会直接编译不过）；新增 `unconfirmed_steps()`（只挑 `Skipped` / `Unverified`；排除 `fucha`，否则同一个故障会被开头那句和下面的清单报两遍）、`is_clean()`；`configure_closing_line` 的门槛由 `is_verified()` 换成 `is_clean()`。未落地的每一步逐条列出，各带原因码和一条能直接粘贴的下一步（`yulan-no-recipient` 指 `moonpub test-yulan --to`，`zanshang-needs-original` 指 `moonpub configure yuanzhuang zanshang`，`moban-not-found` 指向 `[template].name`）。重试命令里的步骤名一律过 `is_valid_configure_step` 再拼，否则会给出 `moonpub configure baocun` 这种被 CLI 判 unknown step 的假命令。

**边界（这条不能省）：** 仍然是**软失败**——不改控制流、不改退出码。微信 API 草稿已经建好，不能因为自动化少发一条预览就把整条命令报成失败（AGENTS.md 发布红线：自动化步骤应优先软失败，不能影响 API 草稿推送主流程）。要修的是「看不见」，不是「没拦住」。同理 `configure_plan` 里两类设计性跳过（合集、未配置 `[template].name`）不计入未落地：它们没调步骤函数、没有结局可记，把用户没请求过的步骤算成未完成，会让每个没配模板的人每次都被警告一遍。

**防复发：** ① 修一类缺陷时必须把同类**全数**扫一遍再收工——本条的七个丢弃点在同一次改动里就能数出来，「已修」指的是家族被清空，不是当天那个用例；② 让「记录结论」只有一个写入点（`record()`），比在每个分支各写一次更难被后续改动漏掉；③ 新旧两个问题分成两个命名不同的谓词（`is_verified` 回答「四项确认落库了吗」，`is_clean` 回答「这轮能不能打对勾」），不要就地放宽旧谓词——它还牵着别的判断（`skipped_fucha_counts_as_verified_because_nothing_was_claimed`）；④ 能把「哪些步骤该被收集」从编排分支里抽成穷尽 match 的纯函数就抽出去——它把一条只能靠真浏览器的约定，变成一条改了就红的名单断言。

**证据：** `src/publish.rs` 的 `ConfigureReport::{unconfirmed_steps, is_clean, record}` 与 `recorded_step` / `unconfirmed_lines` / `unconfirmed_next_command`；九条测试 `a_skipped_preview_send_is_not_reported_as_a_clean_run` / `already_done_steps_are_not_unlanded` / `the_review_step_is_not_listed_twice` / `the_retry_command_never_names_an_unselectable_step` / `a_skip_and_an_unverified_step_get_different_words` / `every_unlanded_step_gets_its_own_line_and_its_own_fix` / `recording_the_review_keeps_the_dedicated_field_and_the_log_in_sync` / `the_default_plan_names_every_step_that_reports_back` / `a_missing_template_points_at_the_config_not_at_a_rerun`；`src/help.rs` 的 `configure` notes 补了一条对外承诺。全量 1841 passed / 1 skipped（本轮新增 9 条；这是**含其它并行会话未提交改动**的混合工作树数字，不是干净 main 叠加本批改动的数字）。变异测试（`--in-diff` 只打相对 HEAD 的改动行）：28 个变异体 → 26 caught / 0 missed / 2 unviable（`StepOutcome` 没有 `Default`，那两个替换编译不过）/ 0 timeout，11 分钟。第一轮跑出过 2 个 MISSED：`delete match arm "moban-not-found"`（我为 yulan / zanshang 两条专用补救各写了断言，唯独漏了 moban）与 `replace run_configure_plan -> ConfigureReport with Default::default()`，本轮由新增的两条测试与一条带理由的排除各自关掉。

**未验证边界：** 本轮没有真 Chrome + 真草稿。「默认流水线该收哪八步」现在是纯函数并有测试，但「循环里确实调了一次 `record`」这三行胶水仍然只有真机能证明——注入验证过：把那行换成 `let _ = (name, landed);` 后 `publish::` 过滤命中的 48 条测试（其中 `src/publish.rs` 35 条）全绿。按仓库纪律不给编排层造假 Page 假装覆盖，改为在 `.cargo/mutants.toml` 登记排除并写明理由与代价（`cargo mutants --list --no-config --file src/publish.rs` 里该函数名下只有这 1 个变异体，加排除后 97 → 96）；把它改成假 `StepIo` 驱动本来可行，但要给 `StepIo` 的异步方法套 `Send` 盒子，代价不成比例。真机核对项：`moonpub push` 一篇未配预览接收人的草稿，收尾应从 `✓ done` 变成带 `moonpub test-yulan --to` 的 `⚠`；配过一次接收人后应回到 `✓ done`。

### Cookie 模式封面必须显式上传并传给建草稿接口

**现象：** Cookie 模式下 `moonpub ship` 推送的微信草稿封面为空；带远程 `cover:` frontmatter 的书评文章上传封面时报 `ret=200002`。

**根因：** 三层叠加——`download_cover` 把 JPEG 字节硬存成 `.cover.png`，声明的 MIME 与真实字节不符被微信拒绝；`create_draft_cookie` 忽略上传结果，封面永远取正文第一个 `https://` 图片；footer 二维码改成 data URI 后正文不再有任何 https 图片，封面彻底落空。

**修复：** 下载按 Content-Type / 魔数决定真实扩展名（`.jpg` / `.png`），写入前清理旧的 `<slug>.cover.*`；`push_article_cookie` 上传封面后把 CDN URL（和 fileid）显式传给 `create_draft_cookie` 作为 `cdn_url0` / `fileid0`，为空才回退到正文首个 https 图；cookie 模式同时把内嵌 data URI 图片（footer 二维码）解码上传 CDN 并替换，避免被微信编辑器剥离。

**补充（2026-07-25 实证）：** `filetransfer?action=upload_material&type=image` 的响应形态取决于 query——不带 `writetype=doublewrite&groupid=1` 时只返回数字 fileid（`content:"100011009"`），带上后才返回真实 `cdn_url`。用 fileid 拼造 `mmbiz.qpic.cn/bizfile/<id>/0` 之类的 CDN URL 会被 `operate_appmsg` 拒绝（ret=-1 系统错误）。封面上传成功后应同时利用两个通道：`cdn_url` 填 `cdn_url0`，数字 fileid 填 `fileid0`。

**防复发：** 图片落盘扩展名必须反映真实字节，不能按目标用途硬命名；草稿封面来源必须显式传递，不能依赖"正文碰巧有 https 图"这种隐式行为；新增图片嵌入方式（data URI、本地路径）都要过 CDN 上传回归；不要凭字段名猜微信接口返回值，先打印真实响应再写解析。

**证据：** `src/ship.rs` 的 `download_cover` / `cover_extension`、`src/push_browser.rs` 的 `UploadOutcome` / `decode_data_uri` 回归测试、2026-07-25 真实《瓦尔登湖》ship 全流程（封面上传 + 二维码 CDN 替换 + 草稿 100011016 + 手机预览 ret=0）。

**文章角度：** "能跑通"和"跑得对"之间隔着隐式假设——封面来自正文第一张图这种约定，一旦正文结构变化就无声失效。

### footer 关注图本地文件必须内联成 data URI，不能裸写相对路径

**现象：** 所有文章的公众号 footer「关注」图在手机预览里裂图不显示，本地 HTML 里 `<img src="wechatmoonpost.jpg">` 正常（浏览器能按相对路径解析），微信编辑器只认绝对 URL 或 data URI。

**根因：** `footer.rs` 渲染 qrcode 时有 `local_to_data_uri` 本地转 base64 逻辑，`follow_image` 分支却把配置值原样写进 `src`——`wechatmoonpost.jpg` 这类裸相对路径在微信编辑器里无法解析，被剥成裂图。qrcode 之所以一直正常，是因为 `render.rs` 先把它 join 成 articles root 绝对路径、`footer.rs` 再转 data URI；follow_image 两条链都缺失，配置里还写着不带 `social/wechat/` 前缀的裸文件名，属于"两处代码不一致 + 配置路径不规范"叠加。

**修复：** ① `render.rs` 对 `follow_image` 同样做 articles-root 相对路径解析（与 qrcode 一致）；② `footer.rs` 对非 URL 的 `follow_image` 走 `local_to_data_uri` 内联，空结果跳过 img 标签（与 qrcode 一致）；③ `moonpub.toml` 把 `follow_image` 改成带前缀的 `social/wechat/wechatmoonpost.jpg`。

**防复发：** footer 任何图片字段（qrcode / follow_image / 未来新增）只允许三种值——http(s) URL、本地绝对路径、相对 articles root 的路径；本地文件一律内联 data URI。footer 新增图片字段时 grep 检查是否都过 `local_to_data_uri`。ship 前核对 HTML 里 `alt="关注"` / `alt="群二维码"` 的 src 是否以 `data:` 开头。

**证据：** commit `5bfaa1d`（footer.rs + render.rs + 配置），2026-09-03 真实 ship（media_id 100012455）：渲染 HTML 含 2 张 data URI（qrcode 299KB png + wechatmoonpost 53KB jpeg，md5 与源文件一致），手机预览 ret=0，关注图正常显示。

### 浏览器句柄必须活到扫码和 session 保存结束

**现象：** `moonpub login` 打开浏览器后很快报 `oneshot canceled`，扫码无法完成。

**根因：** 登录流程提前释放底层 `Browser` 句柄，CDP 会话随之取消。

**修复：** 登录路径持有活跃 `Browser`，直到扫码完成并保存 session。

**防复发：** 登录和扫码恢复路径不能只传递 `Page`；浏览器生命周期变更必须覆盖资源保活回归。

**证据：** `src/cdp.rs`、`PROGRESS.md` 的 2026-06-30 记录。

**文章角度：** 浏览器自动化失败时，问题不一定在扫码，也可能在客户端资源生命周期。

### Headless 模式不能等待用户看不见的二维码

**现象：** 登录态失效后，无界面的后台自动化等待二维码并超时，用户没有可操作的窗口。

**根因：** 可复用 session 的后台流程和需要扫码的交互登录被混在同一条路径中。

**修复：** Headless 下无法恢复 session 时快速失败，提示运行 `moonpub login` 或 `moonpub configure --headed`；临时 profile 明确说明不能复用持久 session。

**防复发：** 不可见流程不得等待人工输入；新增浏览器入口必须明确 `headed`、持久 profile 与临时 profile 的登录语义。

**证据：** `src/cdp.rs` 的 `headless_login_required_message`、`docs/USER_GUIDE.md`。

### 持久 Chrome profile 被占用不是 token 失效

**现象：** 浏览器启动报 `SingletonLock` 或 `ProcessSingleton`，容易被误判成微信登录态失效。

**根因：** 另一个 MoonPub 自动化 Chrome 窗口占用了持久 profile。

**修复：** 将底层错误收敛为可读提示：关闭已有自动化窗口，或显式使用 `--temporary-profile` 做一次性隔离验证。

**防复发：** 浏览器启动异常先区分 profile 锁、登录态失效和后台页面变化；不要把所有失败都提示为重新登录。

**证据：** `src/cdp.rs` 的 `browser_launch_error_message` 回归测试、`PROGRESS.md` 的 2026-07-04 记录。

**补充：** 2026-07-14 的真实回归还确认，另一个 `moonpub test-yulan --headed` 进程占用同一 profile 时，Chrome 有时先表现为“解析 WebSocket 地址超时”，不一定直接返回 `SingletonLock`。排障时应先检查是否已有 MoonPub 自动化进程和同一路径的 Chrome，再重试；不要立即把它归因于微信登录态。

### 微信编辑器定位优先 DOM 结构，不依赖可见文本

**现象：** 创作来源的文本被图标和空白分割，按 `textContent` 查找选项时会偶发失败或误判。

**根因：** 微信编辑器是动态页面，显示文案不是稳定的 DOM 接口。

**修复：** 打开入口使用 `.js_claim_source_desc`，选择固定来源使用 `input[type="radio"][value="4"]`，最后通过 `.js_claim_source_selected` 验证状态。

**防复发：** 自动化优先使用 DOM 结构、class 和 input value；设置步骤软失败，不能影响微信 API 草稿创建。

**证据：** `src/publish_steps.rs`、`docs/BROWSER_AUTOMATION.md`、`PROGRESS.md` 的 2026-07-03 真实回归。

**文章角度：** 为什么 MoonPub 不把浏览器自动化承诺为永远全自动。

### 配置资产与文章相对资产必须有不同解析基准

**现象：** footer 的二维码图片在本地 HTML 中存在，推送微信后却无法上传或显示。

**根因：** 文章内相对图片应以文章目录解析，而配置中的 `qrcode` / `cover` 应以 articles root 解析；两种路径被混用。

**修复：** 渲染时先把配置资产按 articles root 解析为绝对路径，再交给上传逻辑。

**防复发：** 配置路径在配置边界统一归一化；新增配置资产时补 articles root 解析测试，不能复用文章目录规则。

**证据：** `AGENTS.md` 的配置资产约束、`CLAUDE.md` 的历史问题记录。

### 微信封面 media_id 不能当作永久缓存

**现象：** 曾经可用的永久素材被删除后，旧 `thumb_media_id` 导致 `ship` 推送失败。

**根因：** 微信素材生命周期不由本地配置控制，缓存的 media_id 会失效。

**修复：** `ship` 每次生成封面 PNG 并上传，使用本次返回的新 media_id；配置值仅作为最后兜底。

**防复发：** 外部平台资源标识都视为可失效缓存，写清刷新策略和失败恢复方式。

**证据：** `src/ship.rs` 的封面上传行为和对应回归测试、`CLAUDE.md` 的历史问题记录。

### 微信 IP 白名单失败可能来自公网出口漂移

**现象：** 用户已经把前一次 `40164 invalid ip` 中的地址加入白名单，稍后重试仍失败，而且错误中的 `current IP` 已经变化。

**根因：** 微信校验的是每次 API 请求的实际公网出口；家庭宽带、移动网络和旋转代理都可能让出口变化。历史 IP 已在白名单不代表当前请求仍从该地址发出。

**修复：** `40164` 错误除输出当前 IP 外，明确提示先关闭旋转代理或使用稳定出口，再更新白名单；用户文档同步说明不能靠累积历史 IP 解决漂移。

**防复发：** 排查时分别验证默认环境和移除代理后的请求；若两者 IP 相同但与历史值不同，按公网出口变化处理。不要把浏览器登录态、微信 token 过期和 API IP 白名单混为同一类问题。

**证据：** 2026-07-15 同一 `update-draft` 先后返回 `1.80.191.120`、`1.80.191.168` 和 `117.35.173.2`；当前默认与直连均为 `117.35.173.2`。`src/wechat.rs` 的 `errcode_detected` 回归覆盖稳定出口提示。

### 封面截图不能用旧 PNG 的存在性判断本次成功

**现象：** 修改封面模板后重新执行 `cover --screenshot`，命令报告成功，但看到的仍是上一次生成的旧封面。

**根因：** Chrome headless 不会可靠覆盖已有截图文件；截图流程没有先移除旧 PNG，且执行后只检查路径是否存在，导致把旧文件误判为本次生成结果。

**修复：** Chrome 先写入同目录临时截图，确认临时文件真实生成后再覆盖正式 PNG；Chrome 失败时保留上一版可用封面。

**防复发：** 所有固定路径生成物都不能只用“执行后文件存在”证明本次成功；覆盖生成应先写独立临时产物，成功后再替换正式文件。

**证据：** `src/cover.rs` 的 `completed_capture_replaces_stale_png_and_removes_temp_file` 回归测试，以及 2026-07-15 `workflow` 封面真实 PNG 复核。

### 封面原图完整不代表公众号裁切后可用

**现象：** 900×500 原图中的流程卡片和手机模型都完整，但按公众号横版比例居中裁切后，底部素材入口和手机确认按钮被截断；方形缩略图还会切掉左对齐标题。

**根因：** 封面设计只按生成画布排版，没有为公众号列表横图、分享方图和小尺寸缩略图保留共同安全区。

**修复：** 将 `workflow` 封面的标题改为居中布局，压缩流程组件高度，把三类输入、MoonPub 核心和手机确认收进中央横版安全区。

**防复发：** 修改封面后至少检查 900×500 原图、中央 900×383 裁切、500×500 方形裁切和约 360px 缩略图；不能以原图截图作为唯一视觉验收证据。

**证据：** 2026-07-15 对 `docs/MOONPUB_INTRO_ARTICLE_ZH.cover.png` 的三种裁切实测，以及 `AGENTS.md` 的封面视觉 QA 约束。

**防复发工具化（2026-11-29）：** 上面那条"至少检查四种视图"过去只写在文档里靠人肉执行，等于没有护栏。新增 `moonpub cover-safe-zone <article.md>`：纯几何算出三种裁切框（横版 900×383、方图 500×500、缩略图沿用横版框），用像素分析估出内容包围盒并报每个视图的越界比例，同时写出 `<slug>.cover-safe-zone.png` 把裁切框叠在封面上。`preflight` 复用同一套判定、只报 warn 不硬拦。实现中自己踩了两个坑，都已写进测试：① 背景色一开始取四角中位数，第 10 篇封面的左上绿竖条 + 右上渐变把基准带偏，整片深底被误判成内容（bbox 724×454、假警 30%）；改成量化到 16 级后取像素众数。② 包围盒用"任意差异像素的 min/max"，一条 1 列宽的装饰竖条把 x 从 75 拉到 0；改成列/行差异密度超过 8% 才算边界。判定是像素启发式不是 OCR，`cover/safe_zone.rs` 行覆盖 95.70%。

### 手机端公众号排版不能依赖多列表格

**现象：** 项目介绍文章在本地预览中看起来正常，但手机预览里 `meta-strip` 这类两列信息块被压成表格，日期、心情和说明文字挤在一起；资料链接也像普通正文，不够醒目。

**根因：** 微信手机端可读宽度有限，横向 `<table>` 适合少量对齐，不适合承载正文级信息块。裸 URL 之前只按普通文本渲染，缺少链接视觉权重。

**修复：** 将 `summary`、`callout`、`steps`、`checklist`、`key-points`、`photo-grid`、`meta-strip`、普通 Markdown 表格，以及 `comparison` / `concept-card` / `timeline` 等解释图块改为纵向卡片或信息块；行内 Markdown 显式链接和裸 URL 都渲染为加粗高亮链接。

**防复发：** 新增 Markdown / Block / illustration 回归，断言这些手机敏感块不再输出 `<table>`；新增链接高亮回归。新增排版块时先用真实手机预览或至少检查窄宽度截图，不只看桌面本地 HTML。

**证据：** `src/markdown/blocks.rs`、`src/markdown/plain.rs`、`src/markdown/inline.rs`、`src/illustrate.rs` 的回归测试；2026-07-15 真实文章重新渲染后 `layout-audit` 通过，并成功更新同一微信草稿、完整跑通原创 / 赞赏 / 留言 / 创作来源 / 手机预览。

### 输入素材默认保守，视觉分析必须显式确认

**现象：** 照片整理若默认上传图片像素或把模型描述当事实，会造成隐私泄露和内容失真风险。

**根因：** 文件元数据整理与图像可见信息识别是两种不同的数据处理边界。

**修复：** 默认照片路径只处理路径、文件名、大小和修改时间；只有显式 `--analyze-images` 才发送受限数量的图片给 OpenAI，结果写回 Inbox 并标为需要人工核对。

**防复发：** 扩大素材数据范围的能力必须有独立确认；AI 照片描述不得自动作为已证实事实推进到微信草稿。

**证据：** `src/ai_workflow.rs`、`src/intake/photos.rs`、`docs/FIRST_RUN_WALKTHROUGH_ZH.md`。

**文章角度：** 如何把照片变成生活记录，而不让工具替生活编故事。

### Release smoke 必须在大小写敏感路径中运行

**现象：** `v0.4.2` 首次 tag workflow 的 Linux ARM64 archive smoke 因 `Archive-Smoke.md` 与 `archive-smoke.md` 不一致而失败。

**根因：** smoke 标题和后续命令的文件路径大小写不一致，依赖了大小写不敏感环境。

**修复：** 工作流统一使用小写连字符标题，并对官方下载的 macOS ARM64 资产执行无凭证 smoke。

**防复发：** 生成文件后复用实际路径或统一规范化命名；跨平台 release smoke 把大小写敏感环境当作基线。

**证据：** `.github/workflows/release.yml`、`docs/RELEASE_GATE_v0.4.2_ZH.md`、`PROGRESS.md` 的 2026-07-13 记录。

### 草稿标题含空格时自动化找不到目标草稿

**现象：** cookie 模式下 `ship` 推送成功（media_id 已生成），但 `auto_configure` 报 `draft title not found`，调试输出里目标草稿明明排在列表第一位。

**根因：** 草稿卡片 `innerText` 中标题的 ASCII 空格被微信渲染为不换行空格（或多个空白字符），`card.innerText.includes(targetTitle)` 原始字符串匹配失败；调试输出里的卡片文本经过 `\s+ → ' '` 归一化，看起来像匹配。

**修复：** `setup_editor_for_title` 的选择脚本对卡片文本和目标标题两侧都做 `replace(/\s+/g, ' ').trim()` 归一化后再 `includes` 比较（`src/cdp.rs`）。

**防复发：** DOM 文本匹配前先归一化空白；调试输出用的归一化逻辑必须和判定逻辑一致，否则调试信息会掩盖真实不匹配。

**证据：** 2026-07-26 实测 `ship` 全链路：标题 `ship 自动化验证` 归一化后 `click ship 自动化验证 btn[0] of 10`，原创/赞赏/留言/创作来源/预览全部配置成功（media_id 100011077，旧草稿自动删除）。

### 封面装饰文案不能泄漏工具内部构建信息

**现象：** 2026-08-13 用户从已发布公众号文章 URL 复查发现，`geek-black` 封面卡片正文第一屏写着 `$ BUILD NOTES` 和 `moonpub render Paxon Qiao`——工具内部构建信息直接展示给了读者。该样式是默认发布主题，影响面覆盖全部 8 篇已发布文章（08-06 arb-layers → 08-12 ai-judgment / guide-first-flow）。

**根因：** `src/cover.rs` 的 `render_geek_black_cover` 模板把终端窗口装饰标题硬编码为 `$ BUILD NOTES`、底部 meta 硬编码为 `moonpub render {author}`，本意是「终端风装饰」，实际等于把 moonpub 的构建签名泄漏进每篇正文第一屏。其余 11 种封面样式均为中性文案，只有这款中招。ship 流程设计上把封面 HTML 作为正文第一屏卡片拼入草稿（`draft.json` 的 content = 预览外壳 + 封面 HTML + 正文），因此泄漏会完整进入微信草稿并发布。

**修复：** 模板文案改为中性装饰：`$ BUILD NOTES` → `$ TECH NOTES`，`moonpub render` → `WEB3 · DEV`；同步更新 `render_geek_black_cover` 单元测试断言（`contains("TECH NOTES")` / `contains("WEB3 · DEV")` / `!contains("moonpub render")` / `!contains("BUILD NOTES")`）。

**防复发：** ① 新增封面样式时，所有装饰文案必须是通用技术语汇，禁止出现工具名、作者品牌或版本信息（可加测试断言 `!contains("moonpub")`）；② 每次 ship 后抽查已发布文章正文第一屏（浏览器打开 mp.weixin.qq.com 链接，`js_content` 开头应直接是正文标题）；③ 封面 HTML 属于「用户可见内容」，评审视角与正文一致，不能当内部实现看待。

**证据：** `src/cover.rs` `render_geek_black_cover` + `cover::tests` 断言（2026-08-13 更新）；`cargo test` 29 项全过；新二进制 `target/release/moonpub` 重渲染验证 `TECH NOTES` / `WEB3 · DEV` 各 1 处、旧文案 0 处；影响面核对：8 篇已发布文章本地 `.html` / `.draft.json` 全部含旧泄漏文案（用户决策：老文章不动，仅修复模板）。

**文章角度：** 发布流水线里的「装饰性细节」也是产品的一部分——工具把自己的构建签名烙进用户内容，等于把内部实现暴露给读者。

### `--style swis` 打错一个字母，封面悄悄换成暖米褐：exit 0、没有任何报错

**现象：** 2026-11-25 写封面教程时实测 `moonpub cover <md> --style blueprnt`，命令只打一行 `⚠ 未知封面风格 blueprnt，已回退 editorial`，然后 **exit 0 照常生成封面**。生成的是一张暖米褐（`editorial`）封面——而暖米褐正在「禁用黄色」清单里。同一时刻 `moonpub render` 遇到写错的 `theme: blueprnt` 是直接 `Error: invalid theme name` 硬失败、一个字节都不写。

**根因：** `cover::style_from_name` 对未知名字 `unwrap_or(CoverStyle::Editorial)`，早期为了「不让封面生成失败」留的兜底。`cover` 与 `ship` 两个调用点各自把这句降级包成一条 `eprintln!` 告警，没人把它当失败。于是「参数错了」和「参数对了」在退出码上完全一样，下游脚本、`&&` 链、自动化全都放行。2026-08-25 的 D19 事故就是这个模式：请求的风格不存在，封面悄悄换成默认模板。

**修复：** 新增 `AppError::UnknownCoverStyle`（协议码 `invalid_cover_style`），`cover` 与 `ship` 在显式写了未知名字时一律 `return Err`，不再降级。报错给三样东西：用户敲的原文（`unknown cover style: swis`）、最近的正名（`did you mean swiss?`）、清单入口（`moonpub layout-recipes`）。名字恰好是**正文主题名**（`notebook` / `paper`）时不给「你是不是想写」，改说「这是 theme 名，两套清单不通用」——那时用户不是打错字，是搞混了两个参数。

**防复发：** ① 「用户显式写的参数名不存在」一律硬失败，告警 + 继续是最坏的中间态：看起来像成功，实际结果是另一个东西；② 给「你是不是想写 X」之前先判断输入属于哪个清单，跨清单的输入给最近名字等于原地打转；③ 建议候选只从对外公开的正名里挑（`STYLE_NAMES`），别名（`poster` / `grid` / `film`）不参与推荐；④ frontmatter `theme` 当作封面风格的兜底**保持静默**——那是历史行为，对它告警会让每篇设了正文主题的文章都报一次假警。

**证据：** `src/cover/mod.rs` 新增 `unknown_style_error` / `closest_style_name` 与四条测试（笔误提示、主题名误用、离谱名字不硬凑、只推荐正名）；`src/preflight.rs` 的 `cover_style` 检查文案同步改成「`cover` 和 `ship` 会拒绝执行而不是回退」；`cover --style blueprnt` 现在 rc≠0 且不写任何文件。

### 无序列表渲染成两列表格，微信端首列显示为空列

**现象：** 2026-09-09 用户在手机预览里看到文章列表（「正式 release / 安装脚本 / CLI…」）前面空出一列灰色竖条，问「为什么这种表格的前面要空一列」。

**根因：** `src/markdown/plain.rs` 的 `render_list` 把 markdown 无序/有序列表渲染成 `<table>` 两列：首列 `width:34px` 放圆点/编号 span（`text-align:center`），次列放文本。微信端纯样式 span（无文字内容的圆点）不渲染，首列就变成 34px 空列 + 斑马底色，手机上看起来就是「表格前面空一列」。

**修复：** 列表行改为单格布局——标记（圆点/编号）内嵌在文本同一格：`<tr><td style="padding:8px 12px 8px 8px;...">{marker}{text}</td></tr>`，marker 加 `margin-right`。删除独立 34px 首列。

**防复发：** ① 列表/标记类内容禁止用「独立首列 + 样式标记」的两列表格结构，标记必须与内容同格；② 新排版结构 ship 后抽查生成的 HTML：grep `width:34px` 应为 0（列表型）；③ 手机预览（用户真机）是最终验收。

**证据：** `src/markdown/plain.rs` `render_list`（2026-09-09 修复）；`target/release/moonpub` 重渲染 herdr-runtime-2026-09-08：`width:34px` 列表行 0 处、单格列表行 36 处；微信手机预览 ret=0。

### release-please 把自身发版提交当作可发布变更，导致链式发版

**现象：** 2026-10-29 推送一个纯文档提交后，release-please 立刻开出 `chore(main): release 0.4.6`（PR #139），CHANGELOG 里只有一条 `Documentation`；把 `docs` 设为 hidden 并合并 0.4.6 之后，又立刻开出 `chore(main): release 0.4.7`（PR #141），且 CHANGELOG 被灌入 382 行历史 Features。发版变成无限链条。

**根因：** `.release-please-config.json` 的 `changelog-sections` 把 `docs` 与 `chore` 都列为可见类型，而 release-please 的规则是「任何非 hidden 类型的提交都算可发布变更」。合并 release PR 产生的提交恰好是 `chore(main): release X.Y.Z (#N)`，于是「发版 → 产生 chore 提交 → 再发版」形成自指闭环。PR #141 的 Maintenance 分组里确实出现 `* **main:** release 0.4.6 (#140)` 这条自引用记录。

注：382 行历史 Features 被重灌的具体原因尚未定位（`v0.4.6` tag 确认在 HEAD 上、其后 0 提交）；隐藏 `chore` 之后未再复现，仍按未定论处理。

**修复：** 给 `docs` 与 `chore` 两个 section 加 `"hidden": true`（提交 `7abde7b`、`a236059`）；同日再补 `build` 与 `ci`（提交见 `.release-please-config.json` 当前状态）。此后只有 feat / fix / perf / refactor / revert 会触发版本递增。依赖安全升级若需要发版，改用 `fix(deps)` 而不是 `chore(deps)`。

**第四层（2026-10-29 补）：** 修完上面三层后，一个 `ci:` 提交又触发了 `release 0.4.9`（PR #145），CHANGELOG 里只有一条 `CI / Deployment`。说明「可见类型」这个坑不是一次修完的，而是每新增一个类型都要重新判断一次。PR #145 本身是干净的（只有一行、没有重灌历史，证明 `draft: false` + `bootstrap-sha` 的修复生效），但**只改 CI 也升版本号会把版本推高**，因此把 `build` / `ci` 一并 hidden，PR 关闭不发版。判定原则收敛为一句话：**只有用户能感知的变更才发版**，基础设施类（docs / chore / test / style / build / ci）一律 hidden。

**防复发：** ① `changelog-sections` 里任何**不该**触发版本递增的类型（docs / chore / test / style / build / ci）必须 hidden，新增类型时同步判断；② 合并 release PR 后必须确认「没有新的 release PR 生成」再进入下一轮工作；③ 判断 release-please 是否异常，最直接的信号是 CHANGELOG 增量里出现 `release X.Y.Z` 这类自引用条目；④ 每次推送后顺手看一眼 `gh pr list --state open`，出现非预期的 release PR 就地关闭并回查提交类型。

### 合并发版 PR 的那次 push 会开出一个上百行的假发版 PR——但它不能靠跳过 job 解决

**现象：** 每次发布后，main 上立刻多出一个 `chore(main): release X.Y+1` 的 PR，`CHANGELOG.md` diff 有 100 行上下，把 `#150`、`#164` 这类早就发过的 PR 重新列进新版本段落。2026-11-19 一天内连续出现五次（`#226` / `#232` / `#234` / `#236` / `#238`），每次都要人工判据 + 关闭。

**根因：** 发版流程里 tag 是**人工**建的：合并 release PR 之后要等 draft 出现，再 `gh release edit --draft=false` 才生成 tag。而合并动作本身会 push 一次，release-please 恰好在这个「tag 还不存在」的窗口里跑了一遍——找不到发布锚点，只能回溯到很早的提交重算 changelog。squash-merge 让 release PR 的 head SHA 与 main 上的提交 SHA 不同，那个 SHA 也当不了锚点。注意它与上面那条**不是同一个 bug**：这里 CHANGELOG 里没有 `release X.Y.Z` 自引用条目，特征是「历史重列」。

**一次失败的修复（也是真正的教训）：** 试过给 `.github/workflows/release-please.yml` 的 job 加 `if:`，跳过 `head_commit.message` 以 `chore(main): release` 开头的那次 push。看起来正好切中窗口，v0.4.22 发完还专门验证了「下一次真实提交没被跳过」。但下一次发版 v0.4.23 就卡死了：合并发版 PR 后**draft 根本没生成**。原因是 release-please **在同一次 run 里既创建 release draft、又计算下一个 release PR**，两者共用一个 job；`if:` 跳过的是整个 job，不是「只跳算 PR 那一半」。想省掉一个假 PR，代价是断掉「合并 → 等 draft → 人工 publish」这条链的第一环。

**修复：** revert `if:`，恢复每次正常跑。假 PR 继续按 `docs/RELEASE_CHECKLIST.md` 的判据人工关闭——宁可每轮多关一个空 PR，也不能让发版卡死。要根治得换发版模型（让 release-please 直接发 release、放弃人工过一眼这一步），而不是在 job 上加条件。

**防复发：** 判据是「CHANGELOG 增量几十上百行」，不是「版本号跳了」——后者在正常发版时也会发生。更重要的通用教训：**给 CI job 加 `if:` 之前，先确认这个 job 里所有步骤是不是同一件事的两半**。release-please / release-drafter 这类 action 把「建 release」和「算下一个 PR」打包在一起，按 commit message 跳过整个 job 会一起跳掉。验证不能只看「下一次普通提交仍触发」，必须**完整走一遍发版流程**——跳过分支恰恰只在发版那次生效。

**证据：** `#238` 的 CHANGELOG diff `+102`（正常 +7）；加 `if:` 后合并 `#239`（v0.4.23）那次 run `44551734102` 结论是 `skipped`，`v0.4.23` draft 始终未出现；revert 后恢复。

**第二层（2026-12-13 补）：这个假 PR 会自愈，而且能自愈成一条必须被合的真 PR。** v0.4.48 合并发版 PR 后开出的 #342 就是本节的典型：CHANGELOG diff **262 行**，抽出的 `3d73291` / `2b8086f` / `64090c9` 经 CHANGELOG 交叉验证分别已在 0.4.13/0.4.15、0.4.46、0.4.33 发过——按原判据应当「关掉不合」。但本轮之后还往 main 推了一个 evidence 重录 PR，release-please 以已存在的 `v0.4.48` tag 为锚点重算了**同一个 PR**：head `8d34a858` → `880353b9`，diff 掉到 **68 行**，只剩本次该发的三条，变成一个合法发版 PR（已合并为 v0.4.49）。后果不是「多关一个空 PR」而是**少发一个版本**——把「关掉不合」当无条件处置就会撞上。

**修正后的处置：先重测，再决定关不关。** 如果你本轮不再往 main 推任何东西，「关掉」仍然正确；只要后面还要合 PR（evidence 重录、文档归档都算），推完之后必须重新量一次 diff 行数和 SHA 归属再判。

**第三层（2026-12-13 补）：窗口可以被压成 0，不是只能忍。** 根因是「tag 比下一次 push 晚到」，而默认流程里 tag 要等人工 publish 草稿才生成，天然有分钟级间隔。改用本地推 tag 的发版路线后，v0.4.49 把 `gh pr merge 342 --squash` 与 `git push origin v0.4.49` 写进了同一条命令，之后 `gh pr list --state open` 为空——假 PR 一次都没出现。这只是把窗口压掉，**没有换发版模型**，所以不算上面「修复」段说的根治；一旦合并与推 tag 被拆开（比如中间先去做别的），这个陷阱会回来。

**防复发（补）：** ① 判据本身会过期：得手的「假 PR」结论只在那一刻成立，本轮还会往 main 推东西就必须重测；② 做 SHA 交叉验证时参照系写 `origin/main`，本地 `main` 落后一个发版提交时，查本版新加的条目会得空结果，差点误判成「这提交不在 changelog 里」；③ 功能 PR 用 merge 而非 squash 合并时，release-please 会把同一条变更列两次（v0.4.49 的 `**ai:**` 同时指向 merge commit `8aad46a` 与分支内提交 `1629505`），抽 SHA 时要避开这种重复对；④ 合并发版 PR 后，推 tag 与合并尽量放在同一条命令里。

**证据（补）：** #342 diff 262 → 68 行（head `8d34a858` → `880353b9`），合并为 main `39384c1`；`v0.4.49` tag 与 merge 在同一条命令内推送，`gh pr list --state open` 结果为空；`v0.4.49` 的 CHANGELOG 里 `**ai:** 草稿提示先判断再动笔` 出现两行（`8aad46a` 两个父 / `1629505` 一个父）。逐轮命令与 run 号见 `docs/RELEASE_CHECKLIST.md`「陷阱」节与「发布后回归」历史记录。

**证据：** `.release-please-config.json`；PR #139 / #140 / #141（均已关闭或合并）；release-please run `40867017954` conclusion=success 且 `gh pr list --state open` 为空；v0.4.6 release：`https://github.com/qiaopengjun5162/moonpub/releases/tag/v0.4.6`。

**文章角度：** 自动化里的自指陷阱——当一个系统的输出会再次成为它的输入时，一条看似无害的「可见」配置就能把发版变成死循环。

### 本地有真实凭据，测出来的是「本机能跑」，不是「CI 能跑」

**现象：** 2026-10-29 重构 `push` 时把「渲染草稿」挪到了「读取凭据」之后。本机 `cargo nextest run` 593 个测试全绿，推送后 CI 的 `test` job 立刻挂在 `push_auto_render_creates_draft_json`：`push --render` 在无凭据环境下不再产出 `draft.json`。

**根因：** 本机 shell profile 里导出了真实的 `WECHAT_APPID` / `WECHAT_SECRET`，`push_auto_render_creates_draft_json` 走的是 `push_article`，它会先读凭据再渲染；凭据存在时渲染成功，测试就过了。CI 没有这两个变量，同一段代码直接返回 `MissingEnvVar`，渲染根本没执行。**测试断言的是结果，而结果被本机环境变量偷偷满足了。**

**修复：** 把「确保 `draft.json` 存在」整体前移到 `push_wechat_draft` 的最前面：缺草稿且未要求渲染 → `NoDraftJson`；要求渲染 → 先渲染落盘；两者都不依赖凭据（提交 `e5ef3a4` 之后一版）。

**防复发：** ① 本地验证必须**清掉凭据**跑一次：`env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run`，这才是 CI 等价环境；② 任何依赖环境变量存在与否的分支，测试里要用 `env -u` 或显式注入来固定前提，不要依赖「本机正好有」；③ 结论以 CI 为准，本地绿只说明「本机能跑」。

**证据：** CI run `40892503877`（`test` / `coverage` 双红，`push::tests::push_auto_render_creates_draft_json` panic at `src/push.rs:597`）；`env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run` → 593/593 通过；`docs/TEST_COVERAGE_ZH.md`。

**文章角度：** 测试的可信度取决于环境是否被固定——当本机「正好有」某个变量时，绿灯测的是机器，不是代码。

### CI 直接继承 `.cargo/config.toml` 的 target-cpu=native，rustc 以 SIGILL 崩溃

**现象：** 一个只改 Markdown 和脚本的提交，`build` 工作流的 `coverage` job 报错 `rustc ... (signal: 4 (SIGILL) (core dumped))`，`test` job 同时全绿。同一份代码本地和上一次 CI 都没有这个错误。

**根因：** `.cargo/config.toml` 为本地 macOS 开发写了 `[build] rustflags = ["-C", "target-cpu=native"]`。Cargo 的 `RUSTFLAGS` 环境变量优先级高于该配置，但 `test` / `coverage` 两个 job 都没有设置它，等于在 GitHub 的 x86_64 runner 上按编译机的 CPU 特性生成指令。runner 的 CPU 型号不固定，一旦编译期和运行期的 CPU 特性对不上就会出现非法指令；`windows-smoke` 早已用 `env: RUSTFLAGS: ""` 规避，另两个 job 漏了。

**修复：** `test` 与 `coverage` job 都补 `env: RUSTFLAGS: ""`，与 `windows-smoke` 保持一致，让 CI 构建走可移植指令集；`.cargo/config.toml` 保留，只服务本地开发。

**防复发：** 新增任何需要编译或运行 Rust 的 CI job，必须显式声明 `RUSTFLAGS: ""`，不能依赖工作流文件里其它 job 的写法；判断标准是"这个 job 会不会编译 Rust"，会就必须写。此外不要用"只改了文档所以我的 job 不会失败"来跳过排查——本次失败与代码改动无关，是 job 自身配置缺陷被暴露。

**证据：** run `40896232282` 的 `coverage` job 日志（`SIGILL`、`exit status: 101`）；同 run 中 `test` 与 `windows-smoke` 均为 success；修复提交见 `.github/workflows/build.yml` 两个 job 的 `env` 段。

**文章角度：** "只改了文档，CI 却红了"——一次和代码无关的失败，暴露的是 CI 里三个 job 的配置不一致。

### 中文标题生成 ai-lab 封面直接 panic：字符串不能按固定字节切片

**现象：** 给文章起一个正常中文标题（`title: "A一二三四五六七八"`）并选 `ai-lab` 封面样式，`moonpub cover <article.md> --style ai-lab` 直接崩溃退出码 101，stderr 为 `thread 'main' panicked at src/cover.rs:931:16: end byte index 15 is not a char boundary; it is inside '五' (bytes 13..16 of string)`，不产出封面 HTML。同样标题换 `dark` 等其它样式正常，纯英文短标题也正常，因此只在「中文长标题 + ai-lab」这条真实发布路径上暴露。

**根因：** `render_ai_lab_cover` 把转义后的标题按**字节**折行：`else if title.len() > 18 { (&title[..15], Some(&title[15..])) }`。UTF-8 里中文 3 字节、emoji 4 字节，固定字节偏移 15 不保证落在字符边界，切片必然 panic；`title.len() > 18` 用字节数当"标题是否过长"，六个汉字（18 字节）就被误判为长标题。更深一层：`title` 传入前已被 `escape_html`，含 `&amp;` 等 ASCII 实体，切点即使没 panic 也可能把实体切成 `&am` + `p;` 产出破损 HTML。同样根因还存在于 `src/publish.rs` 的 URL 日志 `&cur[..80]`，以及一处测试断言的 `&html[..80]` / `&html[len-80..]`（后者会在断言失败、正在格式化诊断信息时二次 panic，掩盖真实失败原因）。

**修复：** `src/cover.rs` 抽出纯函数 `split_ai_lab_title`：按 `chars().count()` 判断长度，用 `char_indices().nth(15)` 取恒在 char boundary 的切点，并在切点前存在未闭合 `&` 时回退到该 `&`，保证 HTML 实体不被切断；前两个分支改用 `'：'.len_utf8()` / `": ".len()` 表达分隔符长度而非魔法数字 3 / 2。`src/publish.rs` 抽出 `log_url_preview`，用 `char_indices().nth(80)` 截断日志 URL。测试断言的诊断切片改用 `char_indices()` 正反两侧定位。项目 MSRV 为 1.88，而 `str::floor_char_boundary` 到 1.91 才稳定，因此不能图省事用新 API，必须用迭代器显式定位边界。

**防复发：** ① 任何对用户可见字符串（标题、摘要、URL、HTML）的截断/切分，一律用 `chars()` / `char_indices()`，禁止 `&s[..N]` / `&s[len-N..]` 这类固定字节偏移；`grep -rnE '&[a-z_]+\[\.\.[0-9]+\]' src/` 可作为自查入口。② `cover.rs` 新增回归测试覆盖中文 / emoji / 含 `&` 实体 / 全角与半角分隔符，并新增 `all_cover_styles_handle_multibyte_titles` 遍历全部 20 个样式 × 多字节标题，防止新样式再次引入字节切片。③ `publish.rs` 新增 `log_url_preview` 三组边界测试（纯 ASCII 超长、纯中文 81 字节、含中文短 URL）。④ 判断"标题过长"这类语义长度必须用字符数，不用字节数。

**证据：** 修复前真实二进制 `moonpub cover Articles/drafts/demo.md --style ai-lab` 中文标题返回 `rc=101` 及上述 panic 文本，同标题 `--style dark` 返回 `rc=0`；修复后同命令返回 `rc=0`、stderr 为空，6 组多字节标题（含 `R&D ...` 与 emoji）全部正常产出 HTML，`R&amp;D` 实体完整。`cargo test --lib cover::` 53 passed，完整 `cargo nextest run --lib`（排除另一会话在途 `src/illustrate.rs`）690 passed / 11 skipped。

**文章角度：** "一个中文标题让程序崩了"——UTF-8 里"第 15 个字节"和"第 15 个字符"不是一回事，这是中文软件绕不开的边界课。

### 带值 flag 命令的路径必须固定在第 2 个参数：同一个 bug 修了第三遍

**现象：** Obsidian 插件点「AI 润色并推进到微信草稿」必失败：插件拼的 argv 是 `ship --ai <path>`（`main.ts` 的 `buildArgs` 恒定「子命令 + 路径」），CLI 把 `--ai` 当成文章路径，报 `article path must point to a .md file: --ai`。手动调用同样中招：`moonpub cover --style ai-lab a.md` 报 `文件不存在: --style`，真实文章被忽略；`moonpub cover a.md bogus` 返回 rc=0 静默忽略 `bogus`；`moonpub cover a.md --style --screenshot` 把 `--screenshot` 当 style，截图开关静默失效。

**根因：** `render` / `cover` / `publish` / `ship` / `update-draft` / `export` 六个「单路径 + 带值 flag」命令各自把路径写死 `path_arg(rest, 1)`、flag 从 `rest[2..]` 扫；`cover` / `ship` 的 catch-all 是 `_ => {}`，多余位置参数被静默吞掉；`flag_value` 直接取下一个 token，不检查它是不是 flag。更根本的是修复方式本身：PR #168 只给「纯布尔 flag」命令建了统一入口，PR #169 只给「零 flag」命令补了尾部校验，同一类缺陷被按语法形状分批打补丁，每修一组就漏下一组。

**修复：** 新增 `path_and_flags_with_values(rest, usage, value_flags)` 作为唯一扫描器：识别「已知带值 flag + 它的值」，值缺失或以 `--` 开头直接 `MissingValue(flag)`；其余 `-` 开头 token 原样保留，第一个非 flag token 作路径，多余 token 按原顺序交回 arm，由既有 `match` 决定 `UnknownOption` / `UnknownCommand`，从而保持「未知 flag 优先于多余位置参数」的报错顺序。`path_and_flags` 降为 `value_flags = &[]` 的薄包装；`flag_value` 增加同一缺值守卫；六个 arm 统一改用新入口，`cover` / `ship` 的 `_ => {}` 改为 `UnknownCommand`。

**防复发：** ① `AGENTS.md` 写明「单路径 + flag 命令必须走 `path_and_flags*`，带值 flag 必须登记 `value_flags`」，禁止手写 `path_arg(rest, 1)` + `rest[2..]`；② `grep -nE 'path_arg\(rest, 1|rest\[2\.\.\]' src/cli.rs` 作为自查入口（`intake` / `configure` 等结构不同的例外需显式注释）；③ `VALUE_FLAG_POSITIONAL_COMMANDS` 表驱动测试覆盖 6 命令 × flag 前置/后置、多余位置参数、未知 flag、flag 当值、缺路径；④ 已知同类残渣（`intake photos` 的多位置参数、`configure` / `test-yulan` 的手写 flag 循环、`resolve_config` 用第一个非 flag token 当配置锚点）登记在此，避免下一轮从零发现。

**证据：** 修复前真实二进制 `cover --style dark /tmp/x.md` 报 `文件不存在: --style`、`cover /tmp/x.md bogus` 返回 rc=0；修复后前者进入业务层，后者报 `unknown command: bogus` 且 rc≠0；`cover /tmp/x.md --style --screenshot` 报 `missing value for --style`。`cargo nextest run --lib cli::` 91 → 99 passed；插件 argv `ship --ai drafts/post.md` 由 `InvalidArticlePath("--ai")` 变为正常解析出 `ShipAi`。

**文章角度：** 「同一个 bug 修了三遍」——当修复方式是给每类命令各打一个补丁，缺陷就会按语法形状分批复发；真正该收敛的是入口，不是分支。

### radar scrape 抓到缺闭合标签的中文页面直接 panic：字节窗口回退也要对齐字符边界

**现象：** `moonpub radar scrape --platform wechat --keyword 测试 --url file:///tmp/radar-bad.html` 面对一个 220 字节的页面（`<h2>` + 12 组中文、没有 `</h2>`）时退出码 101，stderr 为 `thread 'main' panicked at src/radar/scrape.rs:228:34: end byte index 204 is not a char boundary; it is inside '中' (bytes 202..205 of string)`，一条样本都没抓到。`--url` 是 `docs/COMMANDS.md` 公开的参数，意味着这个解析器要面对任意第三方页面，包括截断页、大写标签和不闭合的脏 HTML。

**根因：** `extract_from_html` 在找不到闭合标签时用固定字节窗口回退：`unwrap_or(content_start + 200.min(text.len() - content_start))`。`content_start` 一定在字符边界（紧跟 ASCII `>`），但 `+200` 不保证：CJK 是 3 字节、emoji 是 4 字节，剩余长度减去 200 后不是 3 的倍数时就切在汉字中间，紧接着的 `&text[content_start..content_end]` 直接 panic。触发条件是页面出现 `<h2` / `<h3` / `<a` 开标签之后，剩余全文找不到对应闭合标签（截断页、大小写不一致的 `</H2>`、只写开标签的脏 HTML），且剩余超过 200 字节。它躲过了上一轮的 UTF-8 扫描，是因为 `src/radar/scrape.rs` 整个文件没有任何 `#[cfg(test)]`，唯一沾边的 `scrape_stores_samples_in_jsonl` 用的是闭合良好的样例。

**修复：** 新增 `floor_char_boundary(text, start, end)`，用 `str::is_char_boundary` 从目标位置向前回退到最近的字符边界（最多 3 步），只替换 fallback 分支；闭合标签正常命中时输出逐字节不变。项目 MSRV 1.88，`str::floor_char_boundary` 到 1.91 才稳定，因此不能直接用标准库。

**防复发：** ① 新增 `src/radar/scrape.rs` 的 `#[cfg(test)] mod tests`（该文件首个测试模块），覆盖闭合中文标题、缺闭合标签（3 字节 CJK）、大写闭合标签、4 字节 emoji fallback、`<script>` 内容剥离、重复标题去重、纯文本无标签；② `AGENTS.md` 把约束从「禁止固定字节截断」扩到「禁止固定字节窗口 / 子串」，并写明新增解析 / 渲染 / 抓取模块必须自带测试模块；③ 自查入口在 `grep -rnE '&[a-z_]+\[\.\.[0-9]+\]' src/` 之外，还要搜 `+ 200`、`+ N` 这类字节窗口算术。

**证据：** 修复前同一命令 `rc=101`、stderr 为上述 panic、`panicked` 计数 1；修复后同一命令 `rc=0`、无 panic，输出 `scraped 1 samples → /tmp/radar-probe/.moonpub/trends.jsonl`。`cargo nextest run --lib radar::` 从 68 passed 增至 75 passed（新增 7 个测试）。

**文章角度：** 「不是所有 200 都是安全的」——抓虫时最危险的偏移往往不是裸常量，而是常量加法：它看起来像个安全窗口，实际是一次字符边界赌局。

### 破坏性命令的多余参数不能静默丢弃：`delete-draft <id> --dry-run` 会真的删草稿

**现象：** `moonpub delete-draft <media_id>` 是直接调微信接口的破坏性命令，没有 dry-run 模式，也不做二次确认。但它在解析层只取 `rest.get(1)`，把后面所有 token 丢掉，于是 `moonpub delete-draft 999999 --dry-run` 返回 `rc=0` 并打印「已删除草稿(浏览器会话): 999999」——调用方以为在预演，实际已经打到删除接口。同类静默丢弃还有：`status junk`、`version junk`、`list-drafts --bogus`、`fetch <url> extra`、`workspace extra`，全部返回 rc=0，把写错的参数当成合法调用。

**根因：** 手写解析器里有一批「固定参数个数」的命令，各自的 arm 直接返回 `Command::*`（`status` / `version` / `workspace` / `layout-recipes` / `list-drafts`）或只取一个 positional（`delete-draft` / `fetch`），从不校验 `rest[n..]` 是否为空。PR #169 的 `reject_stray_args_after_path` 只覆盖了「有一个路径的零 flag 命令」，PR #171 的 `path_and_flags_with_values` 只覆盖了「单路径 + 带值 flag 命令」，**固定 arity 且没有路径概念**的这一组从未被收口。危险程度不是均匀的：只读命令被吞参数只是误导，而 `delete-draft` 被吞掉的恰好可能是 `--dry-run` 这种「我以为安全」的开关。

**修复：** 新增 `reject_extra_args(rest, consumed)`：按命令已经消费的 token 数取 `rest.get(consumed..)`，交给既有的 `reject_unexpected` 判定（`-` 开头是 `UnknownOption`，否则 `UnknownCommand`），并保留后置 `--json` 白名单以兼容既有拼写。七个命令接入：`status` / `version` / `workspace` / `layout-recipes` / `list-drafts` 传 `consumed = 1`，`delete-draft` / `fetch` 传 `consumed = 2`；`help.rs` 给 `delete-draft` 明确写「没有 dry-run，多余参数会被拒绝」。

**防复发：** ① `AGENTS.md` 的 CLI 约束补一条：固定参数个数的命令必须调用 `reject_extra_args`，禁止让 `rest[n..]` 被静默丢弃；② `ZERO_ARG_COMMANDS` 表驱动测试覆盖 5 个零参数命令的「多余 flag / 多余位置参数 / 后置 `--json`」三面；③ 专门的 `delete_draft_rejects_dry_run_instead_of_deleting` 用破坏性命令的真实 argv 锁死这条语义——破坏性命令的「不知道的参数」必须报错，不能退化成默认执行；④ 已知未收口：`new <title>` / `write <idea>` 是自由文本（`moonpub new 我的 文章` 会静默只取「我的」），`intake photos` / `intake feishu` 允许 flag 前置会报误导性错误，`test-yulan --title --headed` 仍会把 flag 当值，均登记待后续处理。

**证据：** 修复前真实二进制 `delete-draft 999999 --dry-run` 返回 `rc=0` 并输出「已删除草稿(浏览器会话): 999999」，`status junk` / `version junk` 均 `rc=0`；修复后同一批命令分别返回 `rc=1` + `unknown option: --dry-run` 和 `unknown command: junk`，`status --json` 仍正常输出 `status/v1` 载荷。`cargo nextest run --lib cli::` 99 → 106 passed（新增 7 个）。

**文章角度：** 「Dry-run 有时候是假的」——最危险的不是命令报错，而是它成功得太安静：用户以为按下了预演按钮，程序收到的却是一张执行票。破坏性命令对未知参数必须零容忍。

### 标题被悄悄砍成第一个词：CLI 不能比底层更笨

**现象：** `moonpub new 我的 第一篇 文章` 返回 rc=0 并打印 `created`，实际只生成 `Articles/drafts/我的.md`，frontmatter 写着 `title: 我的`——「第一篇 文章」两个词凭空消失，用户不打开文件根本看不出来。`write <idea>` 同样只把第一个词交给 AI。`moonpub help preflight extra` 静默丢掉 `extra`，照常输出帮助。`test-yulan --title --headed` 更隐蔽：标题被设成 `--headed`，`--headed` 开关本身也失效。

**根因：** 三层叠加。① `src/cli.rs` 的 `new` / `write` 用 `rest.get(1)` 只取一个 token，而 `src/draft.rs` 的单测明明拿 `"我的 第一篇 文章"` 当标题、生成 `我的-第一篇-文章.md`——底层完全支持带空格标题，反倒是 CLI 把用户输入砍了；中文标题不加引号输入几乎是必然。② 同一批「按语法形状分批收口」的残渣：#169 收零 flag 单路径、#171 收单路径 + 带值 flag、#173 收固定 arity，自由文本 / 单 topic / 手写 index 循环这三条一直没碰。③ `test-yulan` 是唯一还手写 `index += 1` 配 `rest.get(index)` 的带值 flag 命令，直接绕过 #171 加在 `flag_value` 里的守卫——守卫没被复用，就等于没修。

**修复：** 新增 `join_free_text(rest, usage)`：把 `rest[1..]` 的非 flag token 用空格拼成完整文本，放行后置 `--json`（`new` / `write` 不在 `supports_subcommand_json` 里，这个拼写会落到 arm 里），其余 `-` 开头 token 报 `UnknownOption`，空文本报 `MissingValue`；`new` / `write` 接入。`help` 调用 `reject_extra_args(rest, 2)`。`test-yulan` 改成 `rest[1..].iter()` 配 `flag_value`，与 `configure` 同构。不改错误变体、不改退出码、不动任何一条既有文档用法。

**防复发：** ① `AGENTS.md` 把规则收成一句话：**任何命令都不得静默丢掉用户给的 token**，并点名「自由文本走 `join_free_text`、带值 flag 一律走 `flag_value`、禁止 `rest.get(1)` 和手写 index 循环」；② `FREE_TEXT_COMMANDS` 表驱动测试同时覆盖多词中文 / 英文标题、单词标题、trailing `--json`、未知 flag、缺文本五个面；③ `test_yulan_flag_values_reject_a_following_flag` 把「守卫必须被复用」写成测试，避免下次又冒出一个绕过守卫的手写循环；④ 剩余的 `intake photos` / `intake feishu` 多位置参数 + flag 前置已登记待办（它们失败时会明确报错，优先级低于静默截断）。

**证据：** 修前真实二进制 `new 我的 第一篇 文章` → `我的.md` 配 `title: 我的`、`help preflight extra` rc=0；修后 → `我的-第一篇-文章.md` 配 `title: 我的 第一篇 文章`、`help preflight extra` rc=1 报 `unknown command: extra`、`help preflight --json` 仍输出 `help/v1`。`cargo nextest run --lib cli::` 106 → 116 passed（新增 10 个）。

**文章角度：** 「最危险的 bug 是它成功了」——程序返回 0、打印 created，用户却只拿到半句话；验收不能只看退出码，要看产物本身。另外「守卫写好了」不等于「守卫被用上了」，只靠人记得调用，早晚会漏掉一个分支。

### `intake` 把 flag 当文件、把 `--draft` 当关键词：固定索引解析漏掉的最后一种形状

**现象：** 真实二进制取证 6 条：`intake photos --draft photos/day1` 与 `intake photos --analyze-images a.jpg b.jpg` 都报 `missing value for intake photos <file-or-dir> [more files or dirs]`（路径明明给了）；`intake photos a.jpg --draft b.jpg` 报 `unknown command: b.jpg`；`intake feishu --draft minutes.txt` 报 `unknown option: --draft`。最隐蔽的是 `intake feishu --query --draft --push`：`--draft` 被当成 query 关键词后，命令报 `missing value for intake feishu --push requires --draft`——用户写的 `--draft` 凭空消失；`--minute-token --draft --push` 同样。上一轮把它登记为「多位置参数 + flag 前置，失败时会明确报错，优先级低」，实测证明其中还藏着一条静默吞值。

**根因：** `src/cli.rs` 的 `intake` 是「按语法形状分批收口」的最后一块：`feishu` 用 `rest.get(2)` 定来源、`rest.get(3)` 定值，再按来源硬算 `flag_start = 3 | 4` 把剩余 token 全交给 flag 解析器；`photos` 从 `rest[2..]` 扫到第一个 `-` 开头 token 就 `break`，此后所有 token（包括合法路径）都当 flag 处理。两条分支都假定「位置参数在前、flag 全在后」，且都没有复用 #171 加在 `flag_value` 里的「下一个 token 是 flag 即报缺值」守卫——守卫没被复用，等于没装。

**修复：** 新增 `split_intake_tokens(tokens, value_flags)` 单一扫描器：一遍把 token 分成位置参数、布尔 flag、带值 flag 三组，带值 flag 复用与 `flag_value` 相同的守卫（下一个 token 以 `-` 开头即 `MissingValue(usage)`）；未知 flag 仍留在 `flags` 里由既有校验器报 `UnknownOption`。`parse_intake_feishu` / `parse_intake_photos` 分别接手两种形状：feishu 四种来源互斥，混用或缺来源统一报文档用法 `intake feishu <file> | --latest | --query <kw> | --minute-token <t>`；photos 收集任意数量的位置参数。命令枚举、错误变体、JSON 契约与既有文档用法零改动。

**防复发：** ① `AGENTS.md` 把 `intake` 归口写成明确入口（`split_intake_tokens` + 两个 parse 函数），并禁止再出现 `rest.get(2)` / `rest[flag_start..]`；② 8 个表驱动 / 等价性测试覆盖 flag 前置、flag 夹在多个路径之间、四种来源形状的 flag 前置、值 flag 拒绝吞开关、来源冲突、未知 flag 任意位置、无路径、以及「同一批 token 换顺序产出同一个 `Command`」；③ `help.rs` 与两份 COMMANDS 明写「flag 与位置参数顺序无关 / 带值 selector 必须带值」，避免文档继续暗示旧顺序；④ 上一轮 PROGRESS / 两份教训里登记的 `intake` 待办在本轮清账。

**证据：** 修前真实二进制 6 条对照见「现象」；修后 `intake photos --draft <不存在文件>` / `intake feishu --draft <不存在文件>` / `intake photos a.jpg --draft b.jpg` 全部进入业务层报 `No such file or directory`（证明解析放行且未写文件），`--query --draft --push` 改为明确报 `missing value for intake feishu --query <keyword>`，既有拼写 `intake photos <path> --draft --preview --no-open` 行为不变。`cargo nextest run --all-features --lib cli::` 116 → 124 passed。

**文章角度：** 「守卫写好了 ≠ 守卫被用上了」的第二次验证——同一个仓库里第 N 次出现「某个分支绕开公共解析器自己手写索引」；真正能防住的不是再补一个 case，而是让该形状没有第二条解析路径，并用「顺序无关」的等价性测试把契约锁死。

### 参数换个顺序，文章换了套主题：配置发现锚点没跟上 flag 前置

**现象：** 真实二进制对照（隔离目录：`work/moonpub.toml` 设 `[wechat] theme = "blueprint"`，`--articles` 指向一个没有配置的空目录）：`moonpub --json render <article> --author FLAG_AUTHOR` 生成的 HTML 是 `background: #f5f8ff`（blueprint），而只把 `--author` 挪到文章前面写成 `render --author FLAG_AUTHOR <article>`，生成的却是默认白底 `color: #333; background: #fff`。两条命令 rc=0、stdout 一字不差，产物主题却不同。更严重的一组：把 `--articles` 指向一个「父目录里另有 `theme = "ai-lab"` 的 `moonpub.toml`」的子目录，flag 前置那次直接加载了这个无关配置，HTML 变成 `background: #10111f` —— 不只是「漏加载」，还会「加载错项目的配置」。

**根因：** `resolve_config` 用 `rest.iter().skip(1).find(|s| !s.starts_with('-'))` 取第一个非 flag token 当路径锚点，再向上逐级找 `moonpub.toml`。这条规则在「路径必须紧跟命令名」的年代是对的；#168/#171 放开 flag 前置、#174 支持自由文本、#175 允许多位置参数之后，第一个非 flag token 常常是 flag 的值、子命令名或标题词。向上查找于是从错误目录开始：找不到就静默回落到默认配置，找到祖先里的其它 `moonpub.toml` 就更隐蔽。读同一份 argv 的老代码没跟着改，这是新拼写引入的回归。

**修复：** 新增 `config_anchor_candidates(rest, articles_dir)`：把 `rest[1..]` 所有非 flag token 解析成绝对/相对路径候选，用稳定的 `sort_by_key(|p| !p.exists())` 把「真实存在的路径」排到前面、其余保持 argv 原顺序；`resolve_config` 逐个候选向上查找，命中第一个 `moonpub.toml` 即返回。刻意不维护「全局带值 flag 白名单」——那会随每个新命令漂移，而「存在的文件优先」对新旧拼写都成立。显式 `--config` 优先、工作区根目录优先、无路径命令（`status` 等）行为零变化。

**防复发：** ① 4 个测试覆盖 8 组 argv 表驱动（render / cover / intake photos / preview / check 的路径在前与 flag 在前）、「不能加载 decoy 无关配置」、显式 `--config` 与无路径命令不回归、候选排序本身；② `AGENTS.md` 写明锚点不得假设第一个非 flag token，且改 CLI 解析形状时必须做「同一批参数换顺序、产物是否一致」的真实二进制对照；③ 两份 COMMANDS 把配置发现与参数顺序无关写成用户可见契约；④ 上一轮日志里登记的 `resolve_config` 已知残渣在本轮清账。

**证据：** 修前 A/B 产物差异见「现象」；修后 4 组（empty / decoy × 文章在前 / flag 在前）全部 `background: #f5f8ff`。`cargo nextest run --all-features --lib cli::` 124 → 128 passed，全量 749 → 753 passed / 0 skipped。

**文章角度：** 「支持新拼写时，别忘了所有读同一份 argv 的老代码」——解析器放开了顺序，配置发现却还在按旧顺序猜路径；验收不能只看退出码和 stdout，要看产物本身。

### `radar list --platform --keyword` 返回 rc=0 的空结果：最后一个手写解析器

**现象：** 真实二进制审计 `radar` 全家：`radar list --platform --keyword` 返回 rc=0 并打印 `trend samples (empty)`——用户以为按平台查数据，实际 `platform` 被塞成字符串 `"--keyword"`，过滤后必然为空，程序却报告成功；`radar list --platform --keyword 读书` 报的是 `unknown command: 读书`，完全不提 `--platform` 缺值。`radar suggest FIRST.md SECOND.md --platform wechat` 只报 `SECOND.md: No such file or directory`，`FIRST.md` 被静默丢弃；`radar suggest A.md --platform wechat --typo-flag` 对拼错的开关一声不吭；`radar import --platform wechat x.csv` 报 `unknown command: wechat`（把 `--platform` 当成 CSV 路径）。同类问题在 `add` / `scrape` / `analyze` 的带值 flag 上全部复现。

**根因：** `src/radar/cli.rs` 是全仓最后一个没接入公共解析器的模块：每个子命令各自 `while let Some(arg) = args.next()`，取值用裸 `next_arg = args.next().cloned()`，没有 #171 加在 `crate::cli::flag_value` 里的「下一个 token 以 `--` 开头即报缺值」守卫；`parse_radar_suggest` 还有一句 `_ => {}`，未知开关和多余路径直接蒸发；`import` / `analyze` 用 `args.first()` 固定取路径，假定「路径一定在第一个」。前几轮按语法形状分批收口（`src/cli.rs` 里的零 flag / 带值 flag / 固定 arity / 自由文本 / intake / 配置发现）没有覆盖到这个**独立文件里的第二套解析器**——扫描 `src/cli.rs` 时它是干净的，所以一直躲过自查。

**修复：** 重写 `src/radar/cli.rs`：新增 `split_radar_tokens(args, value_flags)` 单一扫描器，一遍拆出「位置参数」与「已登记的带值 flag 值」，取值统一 `use crate::cli::flag_value`（守卫与主 CLI 唯一真源一致）；`RadarTokens` 提供 `require` / `parsed<T>` / `no_positionals` / `single_positional`，六个子命令只声明自己的 `*_VALUE_FLAGS` 常量与必填项。重复 flag、未知开关、多余位置参数一律报错；`import` / `analyze` / `suggest` 的路径与 flag 顺序无关。删掉 `_ => {}`、`next_arg`、`parse_u64`、`parse_radar_article_arg` 等手写路径。命令枚举、错误变体、JSON 契约与全部既有文档拼写零改动。

**防复发：** ① `AGENTS.md` 把 `src/radar/cli.rs` 写进同一条「任何命令不得静默丢 token」约束，点名禁止裸 `args.next()` / `args.first()` / `_ => {}`；② `radar/cli.rs` 自带 11 个单测（原 3 + 新 8）：表驱动覆盖六个子命令的「开关当值」与「末尾缺值」、`suggest` 多余路径 / 未知开关、无位置参数子命令的多余路径、flag 前置等价性、重复 flag、非法数字、既有文档拼写回归；③ `help.rs` 与两份 COMMANDS 明写「顺序无关 / 带值 flag 缺值会报错」；④ 审计入口从「只扫 `src/cli.rs`」改为全仓 grep 手写 `args.next()` / `starts_with('-')`，避免再漏掉独立文件里的第二套解析器。

**证据：** 修前 11 条真实二进制对照见「现象」；修后 `radar list --platform --keyword` → rc=1 `missing value for --platform`，`radar suggest FIRST.md SECOND.md` → `unknown command: SECOND.md`，`--typo-flag` → `unknown option: --typo-flag`，`radar import --platform wechat x.csv` 正确解析到 `x.csv`（业务层报该文件不存在），`radar list --platform wechat` 仍 rc=0。取证全部指向隔离目录且不触发写文件 / 联网，探针目录零文件。`cargo nextest run --all-features --lib radar:: cli::` 208 passed。

**文章角度：** 「成功了但结果是错的」比崩溃更难发现——rc=0、stdout 正常，唯一线索是结果空得不合常理。收口要按「有几套解析器」而不是「有哪些命令形状」来清点：一个独立文件里的第二套手写循环，能让主解析器再干净也白搭。

### `init` 多位置参数静默覆盖 + 子命令 `--help` 只认第二个 token

**现象：** 真实二进制取证：`moonpub init a.toml b.toml` 返回 rc=0 并只创建 `b.toml`，`a.toml` 被静默丢弃（写成别的文件名、跑错目标）；`moonpub init --yes --help` 不显示帮助、反而报 `unknown option: --help`，用户求 help 却吃到报错。两条都是「成功/报错与意图不符」，前一条还静默、后一条把 help 当未知选项。

**根因：** `init` 解析循环对每个非 `-` 前缀 token 直接 `path_arg = Some(v)`，第二个位置参数覆盖第一个、全程零报错。`Options::parse` 只在 `rest.get(1) == "--help"` 时识别子命令帮助——即只认「紧跟命令名的第二个 token」；`init --yes --help` 的 `--help` 在索引 2，于是漏过 help 检测、落到子命令解析器被当成未知选项。老代码假设「位置参数必在固定索引」，而前几轮放开 flag 前置后这个假设对 help 检测也失效了。

**修复：** `init` 第二个位置参数按既有契约报 `UnknownCommand`（与 `browser_flags` / `draft-from-inbox` 一致），不再覆盖。`Options::parse` 改为 `rest.iter().skip(1).any(|s| s == "--help" || s == "-h")`，扫描每个 trailing token。新增 3 个 cli 解析测试：`init` 多余位置参数报错、单一位置参数仍解析、`--help` 在 flag 之后仍命中（既有「`--help` 紧跟命令名」与「单 topic 帮助」测试保持不变）。

**防复发：** `AGENTS.md` 明确「子命令 `--help`/`-h` 必须扫描 `rest[1..]` 每个 token，不能只认 `rest.get(1)`」「`init` 最多一个位置路径，第二个必须报 `UnknownCommand`」。这延续了「任何命令不得静默丢 token」总纲——多位置参数被静默覆盖，本质也是丢 token（只不过丢的是第一个）。

**证据：** 修前 `init a.toml b.toml` → rc=0 + 仅 `b.toml`；修后 → rc=1 `unknown command: b.toml` 且零文件写入。`init --yes --help` 修前报 error、修后输出 `moonpub init` 帮助页（rc=0）。`cargo nextest run --all-features` 764 passed / 0 skipped（+3 新测试）。

### `configure zanshangg` 被静默接收：拼错的步骤名永不执行却照常保存草稿

**现象：** 真实二进制取证：`moonpub --json configure --boguss` 在解析层明确报 `unknown_option`；但 `moonpub --json configure zanshangg`（拼写错误的步骤名）解析层零错误、直接进入浏览器自动化。按代码语义，`run_step("zanshang")` 用精确字符串比较，永远不会匹配 `steps = ["zanshangg"]`，于是「赞赏」步骤被静默跳过，而 `step_baocun` / `step_fucha` 无条件执行、草稿照常保存——用户以为配好了，实际没有，且报告成功。

**根因：** `src/cli.rs` 的 `configure` arm 是全仓最后一个没收口的手写循环，对其他 token 直接 `s => steps.push(s.to_owned())` 照单全收。step 名是 6 个有限枚举（`yuanzhuang` / `zanshang` / `liuyan` / `chuangzuo` / `moban` / `yulan`，定义在 `src/publish.rs`），但解析层没有白名单校验；前几轮按语法形状收口了单路径、带值 flag、固定 arity、自由文本、intake、radar，唯独这个「有限枚举位置参数」形状没碰。

**修复：** 在 `src/publish.rs` 增加 `is_valid_configure_step(name)`，用 `matches!` 匹配同一组 `STEP_*` 常量（与 `run_step` 共用，零清单漂移）；`configure` arm 对每个位置 token 经它校验，未知名报 `UnknownCommand(format!("configure {s}"))`。命令枚举、错误变体、JSON 契约零改动。TDD：先写 `configure_rejects_unknown_step`（对 `zanshangg` / `YUANZHUANG` / `clips` / 中文）跑出 FAIL，显示拼错名被解析成 `steps: ["zanshangg"]`，再实现修复转 PASS；另有 `configure_accepts_every_known_step` 锁住 6 个合法名全部接受。

**防复发：** `AGENTS.md` 明确「有限枚举位置参数必须逐个经共享校验器，禁止照单全收」，并要求校验器与执行方共用同一组常量。这两条把「不得静默丢 token」从「不吞 flag / 多余参数」扩展到「枚举值也不得静默无效」。

**证据：** 修前单测 FAIL（`unwrap_err()` on `Ok(steps:["zanshangg"])`）；修后真实二进制 `configure zanshangg` / `configure YUANZHUANG` → `error/v1` `unknown_command`，`configure --boguss` 仍 `unknown_option`，6 个合法 step 由单测确认全部进入 `Configure { steps }`。全量 `cargo nextest run --all-features` 766 passed / 0 skipped（+2）；clippy `-D warnings`、rustfmt、文档 lint 全过。

### `theme: blu-print` 渲染成功却换了主题：`check --json` 还谎报 `publishable: true`

**现象：** 真实二进制取证：文章 frontmatter 写 `theme: blu-print`（拼错），`moonpub render` rc=0、正常输出 `rendered`，但生成的 HTML 背景是默认 `#fff`；正确拼写的 `blueprint` 应是 `#f5f8ff`，而完全不写 theme 也是 `#fff`。更隐蔽的是配置路径：把 `[wechat].theme = "blu-print"` 写进 `moonpub.toml`，`check --json` 明确回报 `effective_theme: blu-print` + `theme_source: wechat_config` + `publishable: true`，但实际渲染仍是默认主题。`check` 是 Agent 发布前用来验证的命令，它主动确认了一个根本没生效的主题。

**根因：** `Theme::from_name` 的 match 末尾是 `_ => Self::default()`，把任何未知名字静默降级成默认主题。这个兜底对内建主题是安全的，但 frontmatter 与配置都是用户输入，拼错就会中招；而且 `protocol/check.rs` 的 `check_json` 是完全独立的一条路径，直接把配置原文当 `effective_theme` 输出，既不渲染也不校验，于是「报告」和「实际产物」可以永久分叉。前几轮把 CLI 参数解析收口得很严，但**参数值的内容合法性**（有限枚举值）只有 `configure` step 做了校验，主题名漏了。

**修复：** 在 `theme.rs` 抽出私有 `resolve(name) -> Option<Self>` 作为单一真源（含 `geek_black` / `ai_lab` / `one_dark` 历史别名），`from_name` 改为 `resolve(...).unwrap_or_else(Self::default)`，新增 `is_known_name()` 供输入边界校验。`render_article` 在算完 `effective_theme` 后立即校验，未知名返回新增的 `AppError::InvalidThemeName`；`check_json` 同步校验并改为返回 `Result`，不再对无效主题产出 `check/v1` 成功载荷。错误码全链补齐：`ErrorCode::InvalidThemeName` + `ALL`（23→24）+ `as_str` / `summary` / `example_next_step` / `classify` / `all_failures` 样本，确保注册表与分类函数零漂移。命令枚举、既有 JSON 载荷结构零改动。

**防复发：** `AGENTS.md` 明确「主题名与 `configure` step 同属有限枚举，必须经共享校验器，且渲染与 check 两处入口都要拦；校验器与执行方共用同一个 `resolve()`」。测试用 `for name in Theme::names()` 把注册表每个名字都过一遍 `is_known_name`，新增主题却忘记更新 `resolve()` 会立刻失败；另有拼写变体表（`blu-print` / `BLUEPRINT` / `blue print` / 空串）锁住拒绝行为。

**证据：** 修前真实二进制 `render` rc=0 但主题 `#fff`、`check --json` 谎报 `effective_theme: blu-print` + `publishable: true`。修后 `render` 与 `check --json` 均返回 `error/v1` `invalid_theme_name`（`command` 分别为 `render` / `check`）；清理旧产物后复跑，拼错主题零 HTML / 零 draft.json 写入；合法 `blueprint` 仍 `#f5f8ff`、合法别名 `ai_lab` 仍正常渲染。全量 `cargo nextest run --all-features` 766 → 772 passed / 0 skipped（+6）；clippy `-D warnings`、rustfmt、文档 lint 全过。

### `radar import` 把 `likes=abc` 当成空值：rc=0 报成功，互动数据全丢

**现象：** 真实用户路径 `moonpub radar import trends.csv`：CSV 的 `likes` 列填了 `abc`（或 `N/A`、负数、`1.5`、超出 u64 范围），命令 rc=0 打印 `imported 2 samples`；样本落库后 `likes` 却是 `None`，`radar analyze` 按互动量排序时这些文章直接沉底。用户看到的是一次成功导入，实际填过的数据被悄悄抹掉，而且 stdout / stderr 都没有任何线索指向那一列。

**根因：** `src/radar/import.rs::import_csv` 用 `get_u64 = |idx| get(idx).and_then(|v| v.parse().ok())` 读数值列。上层 `get()` 已用 `.filter(|s| !s.is_empty())` 区分了「没填」和「填了」，所以进到 `parse().ok()` 的 `v` 都是用户明确写过内容的字符串；`.ok()` 把解析失败统一压成 `None`，与「这一列没填」合并成同一状态。此外代码逐行 `add_trend_sample` 边解析边写，即便之后改成报错，先前的行也已落库、重试会重复导入。前几轮把 CLI token 与有限枚举值的校验收得很严，**单元格内容合法性**这一层却漏了。

**修复：** 用 `parse_metric` 闭包替代 `get_u64`：空单元格（列缺失或没填）仍是 `Ok(None)`，非空但 `parse::<u64>()` 失败则返回 `AppError::InvalidCsv("line {n}: invalid unsigned integer in '{column}' column: {value:?}")`，带物理行号、实际表头列名与原始值（复用已有错误码，不新增枚举）。循环加 `enumerate()` 得到准确行号（表头算第 1 行）；改为先把全部合法行解析进 `Vec<TrendSample>`、校验通过后再统一写盘，失败时零写入。命令枚举、错误变体、JSON 契约与合法 CSV 行为零改动。

**防复发：** `AGENTS.md` 明确「可选数值列是『没填可以、填了必须合法』，禁止用 `.parse().ok()` 把非法值压成 `None`；批量导入先全量校验再写入，禁止半成品」。回归测试锁三种场景：非法数值被拒且报错带行号 / 列名 / 原值、失败后零样本落库、空单元格仍保持 `None` 且导入成功。审计入口从「只看参数解析」扩展到「看解析后的值内容」。

**证据：** 修前 TDD 红：`import_csv` 对 `likes=abc` / `comments=N/A` 返回 `Ok("imported 2 samples")`，两条新测试 FAIL。修后真实二进制：`radar import trends.csv`（含非法 likes）→ rc=1 `Error: invalid csv: line 3: invalid unsigned integer in 'likes' column: "abc"`，隔离目录只有输入 CSV、零样本文件；合法 CSV 仍 rc=0 `imported 1 samples`。`cargo nextest run --all-features --lib radar::` 86 passed（+3）。

**文章角度：** 「没填」和「填错了」是两种完全不同的用户意图，把它们合并成同一个 `None`，程序就失去了报错的能力——这类静默降级比崩溃更难发现，因为 stdout 一切正常。

### `moonpub humanize` 处理中英混排直接 panic：30 字节回退窗口没对齐字符边界

**现象：** 真实二进制取证：给含 `——确保abcdefghij中文测试内容继续写下去`（破折号解释句，后面没有句号 / 分号 / 换行）的文章跑 `moonpub humanize <article.md>`，直接 rc=101、stderr 是 `panicked at src/humanize.rs:133:13: end of range should be a character boundary`，文章一字未改；换成正常中文句子则 rc=0。`humanize` 是文档公开的本地命令，也会被 `render --humanize` 走到；写技术文章时「——确保 API 和 Webhook 的中文说明……」这类中英混排很常见。

**根因：** `src/humanize.rs::break_parallelism` 处理 `——确保` 时先找 `。；\n` 当句子边界，找不到就用回退窗口 `start + 30.min(out.len() - start)` 作删除终点。`start` 来自 `find("——确保")`，一定在字符边界，但 `+30` 是**字节**数：前面 10 个 ASCII 加后面 3 字节一个的汉字，30 正好落进第三个汉字中间，`out.replace_range(start..segment_end, "")` 随即 panic。这是 UTF-8 固定字节偏移的又一种形态（字节窗口），上一轮修 `radar/scrape.rs` 时已在 `AGENTS.md` 立过铁律，但自查只扫了 markdown / theme / scrape 等模块，`humanize.rs` 躲过去了——它只有 6 个测试，没有一条覆盖 `——确保` 的无标点回退路径。

**修复：** 回退分支改为遍历 `out[start..].char_indices()`，累加 `ch.len_utf8()`，取「不超过 30 字节」的最后一个字符边界当 `segment_end`；有标点的原路径逐字节不变。MSRV 1.88 没有 `floor_char_boundary`，不靠新 API 图省事。同文件另一处字节切片 `start + end + 6`（6 正好是「而且」的 UTF-8 长度）经复核恒在边界，未动。

**防复发：** `AGENTS.md` 字符串边界铁律点名 `break_parallelism` 这个坑，明确「任何取 N 字节窗口后切片 / 替换的逻辑，必须先用 `char_indices()` / `is_char_boundary` 对齐」。新增两条测试：精确的 ASCII + 汉字触发点，以及表驱动覆盖 emoji / 纯中文 / 纯 ASCII / 短文本的 `——确保` 回退路径；测试直接调 `humanize()`，后续任何 phase 改动引入同类 panic 都会立刻红。

**证据：** 修前真实二进制 rc=101 + `end of range should be a character boundary`，正常对照文章 rc=0；TDD 两条新测试红在同一行。修后同一输入 rc=0、输出 `测试内容继续写下去`，更真实的文章（含 API / Webhook 中英混排、无句号结尾）rc=0 且破折号解释句被正确删除；`humanize::` 8 passed（+2）。

**文章角度：** 「没找到标点就取 30 个字节」读起来很合理，直到第 30 个字节落在汉字中间。UTF-8 的坑不只在 `&s[..N]`，任何「偏移 + 字节常数」的窗口算法都要先对齐再切。

### 微信摘要 120 字上限被当成 120 字节：preflight 报 pass，draft.json 只剩 40 字

**现象：** frontmatter `digest` 写 100 个汉字（100 chars / 300 bytes），`moonpub render` 仍 rc=0 输出 `rendered`，但生成的 `<slug>.draft.json` 里 `digest` 只有前 40 个字；同一篇文章跑 `moonpub preflight` 却明确打印 `digest_limit [pass]: digest within 120-char limit (100 chars)`。`render` / `push` / `ship` 都走 `build_draft_json`，所以问题会一路带到微信草稿；质量门说通过，产物却是半句话，stdout / stderr 没有任何线索指向单位错误。

**根因：** `src/render.rs::build_draft_json` 用 `120usize.min(digest.len())` 作截断终点，`digest.len()` 是**字节数**；`while !digest.is_char_boundary(end) { end -= 1; }` 只把切点回退到合法边界、避免 panic，并不改变「120 字节 ≈ 40 汉字」的事实。而 `src/preflight.rs` 对同一上限用 `d.chars().count()` 校验，注释还专门写明 character-based (not UTF-8 bytes)。校验端与写入端单位不一致，产物可以永久偏离质量门结论。

**修复：** 改成字符语义：`match digest.char_indices().nth(120)`，有第 121 个字符时取它的字节下标 `&digest[..byte_idx]` 截断，没有则原串逐字节返回。`char_indices()` 天然给出合法边界，MSRV 1.88 没有 `floor_char_boundary` 也不受影响；≤120 字符（含空串、短摘要、恰好 120 字）行为逐字节不变，`escape_json` 与 JSON 结构零改动。

**防复发：** `AGENTS.md` 新增「N 字限制」铁律：`str::len()` 是字节数，校验端与写入端必须同口径，禁止 `N.min(s.len()) + is_char_boundary` 这种只防 panic 的写法。新增 5 条测试：100 汉字不腰斩、115 ASCII + 5 汉字恰好 120 字符不截断、121 汉字截到 120、短摘要控制、纯 ASCII 121 控制；真实二进制前后对照 40 → 100，控制用例 2 → 2。

**证据：** TDD 先红：前三条分别报 `left: 40 / right: 100`、`left: 116 / right: 120`、`left: 40 / right: 120`，两条控制用例绿；修复后 7/7 绿。真实二进制（隔离临时目录）：修复前 `cjk` draft digest 40 字、`control` 2 字，preflight 对 100 字摘要报 pass；修复后 `cjk` 100 字、`control` 2 字，preflight 结论不变。

**文章角度：** 「同一个限制，校验一遍、写入一遍」最容易出现单位分叉。字节数能防崩溃，但不能防中文被静默腰斩；只有校验和写入共用 `chars()` / `char_indices()` 口径，质量门的 pass 才和产物一致。

### 无空格井号标题与表格管道符：微信正文里的两个排版泄漏

**现象：** 真实二进制 `moonpub render` 取证两处异常。① 中文作者写 `#小标题`（井号后无空格）时，标题没被识别，井号原样暴露在正文里变成一行 `#小标题`；只有写 `# 小标题`（带空格）才渲染成标题。② 表格单元格写 `| a \| b |`（转义管道）或 `` | 正则 | `a|b` 匹配 | ``（行内代码含管道）时，单元格被从中间劈开：`a \| b` 渲成标签 `a \` + 值 `b`，`` `a|b` `` 变成裸反引号 `` `a `` 且后面列丢失；只有表头没有数据行的表格还会吐出一个空 `<section>`。

**根因：** `src/markdown/plain.rs` 的标题判定是四个 `line.strip_prefix("# ")` 分支，硬性要求井号后跟一个空格——这是 CommonMark 的习惯但不符合中文写作实际（`C#`、`#话题` 在正文中间则本来就该保留，行首无空格标题却要识别）。表格用朴素 `inner.split('|')` 切单元格，不知道 `\|` 是转义、也不知道反引号里的 `|` 是代码内容，于是所有管道一律当分隔符。

**修复：** 抽 `heading_parts()` 单一判定：数行首连续 `#`（1~4 个，`#####` 不识别），`trim()` 后正文非空才算标题，1/2 级映射 h2、3→h3、4→h4；只认行首，正文中间的井号不受影响。表格改用 `split_table_cells()`，逐字符扫描：反引号切换 `in_code` 状态、遇到 `\` 紧跟 `|` 就吃成字面量、只有不在代码态的 `|` 才切列；headers 与 rows 从 `&str` 改为拥有所有权的 `String` 以承载去掉反斜杠后的内容；无数据行时提前返回空串，不再吐空 section。

**防复发：** `AGENTS.md` 点名 `heading_parts()` / `split_table_cells()` 为唯一入口并禁止退回散落分支与朴素 split；新增 3 条测试：无空格井号标题（含正文井号不误伤）、转义管道与行内代码管道不切坏、只有表头不吐空 section。修后真实二进制复核：无空格标题输出 `<h2>无空格标题</h2>`、`C#` / `#话题` 仍留在正文，`a \| b` 显示为 `a | b`、`` `a|b` `` 完整渲成 code span、空表格零 section。

**证据：** TDD 三条先红（分别得到井号原样正文、切坏的 `a \` 标签、空 `<section>`），修复后全绿。取证目录隔离在 `/tmp`，不碰用户 Obsidian 数据；WIP `src/cover.rs` / `src/illustrate.rs` 备份后临时还原到 HEAD 取证、复核 sha256 精确复原，未进提交。

**文章角度：** 「分隔符就是分隔符」是纯 ASCII 时代的直觉；一旦内容里有转义和代码，朴素 split 就会把用户的一个单元格拆成两列。标题同理——「井号后必须有空格」是规范，但用户不会因为你遵循规范就少写错别字。

### 一个孤立的竖线让整篇文章渲染崩溃：首尾判定不等于合法区间

**现象：** 真实二进制取证：文章正文里出现单独一行 `|`（复制残留、写了一半的表格都很常见），`moonpub render` 直接 rc=101，panic 在 `src/markdown/plain.rs:248` — `byte range starts at 1 but ends at 0`，整篇文章一字未改。把那行去掉就 rc=0 正常输出。

**根因：** 主循环与 `render_table()` 都用 `trimmed.starts_with('|') && trimmed.ends_with('|')` 判定表格行。单独一个 `|` 同时满足首尾两个条件，于是被塞进 `table_buf`，随后 `&trimmed[1..trimmed.len() - 1]` 中 `len == 1`，切片区间变成 `[1..0]`，直接 panic。上一轮刚把单元格切分升级成尊重转义与行内代码，却漏了回头检查「进入切分的前置条件」本身——首尾字符判定只说明了瓷器长什么样，没保证它至少有两个字节。

**修复：** 抽 `is_table_row(trimmed)` 作单一判定：`trimmed.len() >= 2 && trimmed.starts_with('|') && trimmed.ends_with('|')`，主循环与 `render_table()` 共用。孤立的 `|` 不再被当成表格行，落入普通正文路径按 `<p>|</p>` 原样保留——既不 panic，也不静默丢掉用户内容。合法表格的解析与产物逐字节不变。

**防复发：** `AGENTS.md` 点名 `is_table_row()` 为表格行唯一入口，禁止只判首尾就切片。TDD 两条先红（都复现同一 panic）后绿：一条覆盖正文中间孤立 `|`，一条覆盖两个完整表格中间夹孤立 `|`（确认不会把前后表格一起带崩）。修后真实二进制：同一触发文章 rc=101 → rc=0，`|` 成为正文段落、前后正文都在；正常表格对照 a/b 两行渲染不变。

**证据：** 全量 785 → 787 passed（+2），质量门 6/6；取证隔离在 `/tmp`，WIP `src/cover.rs` / `src/illustrate.rs` 备份后临时还原到 HEAD 取证、复核 sha256 精确复原，未进提交。

**文章角度：** 一个只检查「首尾是什么」的判定，会把长度为 1 的边缘输入放进为长度 ≥ 2 准备的切片里。崩溃不在表格解析逻辑里，而在「这行算不算表格」的入口处——防御要加在门禁上，不是加在门内的每一条走廊。

### BOM 与写反的方括号：两个藏在 frontmatter 入口的元数据杀手

**现象：** 真实二进制取证两处。① Windows 记事本保存的文章开头带 UTF-8 BOM（U+FEFF），`moonpub render` 仍 rc=0 打印 `rendered`，但 `draft.json` 的 title / digest 全是空字符串、`theme: blueprint` 静默退回默认主题，YAML 那几行连 BOM 字符一起被塞进正文渲染；`preflight` 报 `title_required [fail]: title missing`——用户明明写了 title。② frontmatter 写 `tags: ]生活[`（方括号写反），`moonpub render` 直接 rc=101 panic 在 `src/article.rs:204` — `byte range starts at 14 but ends at 6`，整篇零改动。正常文章对照 rc=0。

**根因：** ① `parse_frontmatter()` / `strip_frontmatter()` 都用 `md.trim_start()` 找 `---` 开头，但 BOM 不属于 `char::is_whitespace()`，`trim_start()` 去不掉，于是 `starts_with("---")` 失败、整段 frontmatter 被当成正文。② `parse_yaml_string_array()` 用 `find('[')` 和 `rfind(']')` 定位，`]生活[` 里 `]` 在 `[` 前面，直接做 `[bracket_start+1..bracket_end]` 变成 `[14..6]` panic。两处都在 frontmatter 入口，都是「输入形态没校验就当成正常结构处理」。

**修复：** ① 抽 `strip_bom(md)` 单一 helper，`parse_frontmatter()` / `strip_frontmatter()` 先剥 BOM 再 trim；`strip_frontmatter()` 的「无 frontmatter / 不完整」返回路径也剥 BOM，让 BOM 后的正文 H1 仍能提取到标题。② `parse_yaml_string_array()` 切切片前校验 `bracket_end > bracket_start`，方括号写反按空数组处理。合法文章逐字节不变。

**防复发：** `AGENTS.md` 点名 `strip_bom()` 为 frontmatter 必备前置、方括号切片必须先校验顺序；新增 4 条测试：BOM frontmatter 解析、BOM 正文不泄漏 YAML、写反方括号不 panic、BOM + 无 frontmatter 的 H1 仍可提取。修后真实二进制：title/digest 恢复、YAML 与 BOM 字符不再进正文、`preflight` 的 `title_required [fail]` 消失（digest_limit 转 pass），tags 写反 rc=0 正常渲染，对照文章不变。

**证据：** TDD 四条先红（title 全 None / YAML 泄漏 / 同一 panic / H1 提取失败）后绿；全量 787 → 791 passed（+4）。取证隔离在 `/tmp`，WIP `src/cover.rs` / `src/illustrate.rs` 备份后临时还原到 HEAD 取证、复核 sha256 精确复原，未进提交。

**文章角度：** 「文件开头有几个看不见的字符」和「用户把方括号打反了」都不是罕见输入，而是编辑器默认行为与普通人手抖。解析器若假设输入总是规范形态，失败方式不是报错而是静默丢失或崩溃——入口处的宽容，比事后补救便宜得多。

## 新记录模板

```markdown
### <现象或失败信息>

**现象：** <用户看到什么，影响到哪条路径。>

**根因：** <已经验证的原因。>

**修复：** <最终代码或流程修复。>

**防复发：** <测试、约束、监控或文档入口。>

**证据：** <源码 / 测试 / PR / 文档，不含敏感数据。>

**文章角度：** <可选，适合转化成哪篇公开文章。>
```

## 2026-11-17 命令注册表与解析器的双向桥接测试

**现象：** 帮助注册表（`help::COMMANDS`，44 条）、CLI 解析器 `parse_command` 的命令名分支、结构体化 JSON 输出的名单（`supports_subcommand_json` 字符串清单 + `has_structured_json_output` 枚举清单）是四份独立维护的清单。历史上 #150 / #155 / #160 / #177 四个 PR 都在补「某一处加了命令、另一处忘了同步」的漂移：notion 里注册了、解析器报 unknown，或文档说支持 `--json`、实际被当普通参数吞掉。

**根因：** 只有一个方向的测试（注册表 → 四份文档），没有任何测试把「注册表 ↔ 解析器」「JSON 名单 ↔ 注册表」对起来；唯一相关测试 `trailing_json_is_stripped_for_every_machine_readable_command` 内联了一份手写数组，再逐个断言 `supports_subcommand_json(name)`——拿自己的手写副本测自己，两份一起漂移时永远绿。

**修复：** 在 `src/cli.rs` 测试模块抽 `JSON_CAPABLE` 共享常量（旧自证测试改为读它），新增两条桥接测试：`every_registered_command_is_recognized_by_parser` 遍历 `COMMANDS`，用 `parse_command(spec.name, …)` 断言没有一个被报 `UnknownCommand`；`every_json_capable_name_is_a_registered_command` 遍历 `JSON_CAPABLE`，断言每个名字 `for_command(name)` 都在注册表。刻意不把 `version` 加进 `has_structured_json_output`——它走 fallback 包装，是设计如此，不是漂移。

**防复发：** `AGENTS.md` 点名两条桥接测试和共享常量，禁止再写自证测试。受控变异取证：删掉 help 里的 `version` 条目 → 反向桥红；把 help 里 `status` 改名 → 正向桥红；恢复后三条全绿。注意 `cp` 恢复文件后 Cargo 可能因 mtime 未变而复用旧目标文件，务必 `touch` 或确认指纹后重编。

**文章角度：** 「同一份事实存了三份」本身不可怕，可怕的是只有单向核对。单向测试保证 A 出现时 B 也在，却抓不到 B 多出来的幽灵项；真正的护栏要双向走一遍，并且每一侧都从独立真源派生——拿自己的副本测自己，只会把漂移锁得更死。

## 2026-11-18 安装链接写死版本号，三份新用户入口文档落后十个版本

**现象：** `docs/USER_GUIDE.md`、`docs/USER_ONBOARDING_ZH.md`、`docs/USER_ONBOARDING.md` 的安装命令都写死 `releases/download/v0.4.2/...`，而 GitHub Latest 与 `Cargo.toml` 都已是 `v0.4.13`（2026-11-06 发布）。新用户按这三份文档装，会拿到 2026-06-23 的二进制，比当前落后 10 个版本；而这三份文档分别自称"用户使用说明书""完整用户指南"。同时 `ROADMAP.md` 的「当前源码版本」停在 `v0.4.12`，`docs/PROGRESS.md` 存根仍写着 `v0.4.2` / `v0.4.1`。

**根因：** 2026-11-06 修过同一类问题（`docs/index.html`、`docs/slides.html`、`GETTING_STARTED.md` 改为 `releases/latest/download/`），但那次是逐文件手工点修、没有留下任何机读约束，于是 `USER_GUIDE` 与两份 `USER_ONBOARDING` 被漏掉；`ROADMAP` 与 `docs/PROGRESS.md` 不在那次范围内，继续按老写法漂移。`docs/PROGRESS.md` 更典型：它本来是"给旧链接用的重定向存根"，却又抄了一份"当前摘要"，等于给同一事实造了第二个真源。

**修复：** 三份入口文档的安装链接统一改成 `releases/latest/download/<asset>`（GitHub 的 `latest` 别名随 release 自动跳转，不需要改版本号），文字同时说明"不用记版本号、每个包配同名 `.sha256`"；`ROADMAP.md` 的当前源码版本按真源改为 `v0.4.13`；`docs/PROGRESS.md` 整段删掉"当前摘要"，只留"统一看根目录 `PROGRESS.md`"的说明与 `moonpub --version` / `--json doctor` / `--json workspace` 三条自查命令——消灭第二真源，而不是同步它。

**防复发：** 新增 `tests/doc_version_contract.rs` 三条契约：① 递归扫描仓库内 `.md` / `.html`，活文档出现 `releases/download/vX.Y.Z` 即失败（快照文档按 `RELEASE_NOTES_v*` / `RELEASE_GATE_v*` 文件名前缀与 `LAUNCH_ARTICLE_ZH.md` 显式白名单放行，白名单要求写明理由）；② `ROADMAP.md` 的「当前源码版本」必须等于编译期 `env!("CARGO_PKG_VERSION")`，发版抬版本后忘了同步即刻变红；③ `docs/PROGRESS.md` 不得再出现「当前源码版本」字样，防止有人把摘要抄回去。受控变异取证：把 `USER_GUIDE` 的 `latest` 改回 `v0.4.2`、`ROADMAP` 改回 `v0.4.12`，两条契约同时变红且报错直接给出文件行号与修法；恢复后三条全绿。

**证据：** `docs/USER_GUIDE.md`、`docs/USER_ONBOARDING.md`、`docs/USER_ONBOARDING_ZH.md`、`ROADMAP.md`、`docs/PROGRESS.md`、`tests/doc_version_contract.rs`；GitHub Latest 实测 `v0.4.13`（2026-11-06），`Cargo.toml` 与 `.release-please-manifest.json` 同为 `0.4.13`。

**文章角度：** "改成最新链接"是一次修复，"让旧写法再也过不了 CI"才算修完。同一个问题修过一遍还复发，通常不是手滑，而是那次只改了文件、没改规则。尤其当文档自称"存根"却仍抄一份数据时，它就成了第二个真源——对付第二真源的办法是删掉它，不是同步它。

## 2026-11-18 省略首尾竖线的 Markdown 表格整块漏成正文，微信里露出一排 `|`

**现象：** 手写或粘贴来的 Markdown 表格经常省略首尾竖线（`日期 | 事件 | 备注` / `--- | --- | ---` / `11-01 | 报名 | 20 人`）。这是 GFM 合法写法，但 `moonpub render` 把它整块当正文，微信里出现三段带竖线的段落。用户长期反馈的「表格在微信公众号上显示异常」有一类就是这个。

**根因：** `is_table_row()` 的契约是「trim 后长度 ≥ 2 且首尾都是 `|`」。这个条件是为修「孤立 `|` 触发 `[1..0]` panic」而收窄的，收窄后顺带把无边框写法整类排除在表格识别之外——只看行的两端，不看 GFM 真正的表格信号（表头行 + 分隔行）。判定与渲染还各自散落一份「剥首尾竖线」的假设（`&trimmed[1..trimmed.len() - 1]`），无边框行即便进了表格也会被砍掉首尾各一个字符。

**修复：** 表格识别统一成三种入口：① 传统带首尾竖线；② 本行含 `|` 且下一行是分隔行（`is_delimiter_row()`，每格形如 `:?-+:?`）；③ 已在表格块内、含 `|` 且列数与表头一致（`is_table_continuation()`）。新增 `strip_edge_pipes()` 统一切分前剥边，代替 `[1..len-1]` 切片；结尾是转义管道（`\|`）时不剥，那属于单元格内容。单独一行 `---` 仍是分隔线，不当单列表格。列数不一致的续行退回正文而不是吞进表格——宁可原样显示，也不猜。

**防复发：** 三条 TDD 用例：无边框表格必须渲染成一张卡片且正文不残留 `|`；表头带边框、数据行不带的混合写法必须留在同一张表里；只有「含 `|` 但下一行不是分隔行」的正文（如 `用 A | B 表示两个变量。` 后紧跟 `---`）必须保持正文，不许凭空造卡片。受控变异：把 `starts_table` 退回 `is_table_row(trimmed)`，前两条立刻变红，恢复后全绿。另外用 400 行随机管道 / 反斜杠 / 中文混排喂给 `render`，退出码 0、无 panic。

**证据：** `src/markdown/plain.rs`（`strip_edge_pipes` / `is_delimiter_row` / `is_table_continuation` / `render_table`）、`src/markdown.rs` 三条新用例；真实二进制渲染无边框表格后，正文 `|` 残留 0 处，两处示例表格都成为卡片。

**文章角度：** 表格判定收窄是为了修 panic，但收窄只该收到「不 panic」为止，不该顺手把一种合法写法整类排除。当判定条件描述的是「这一行长什么样」而不是「这一块是什么结构」时，异常输入就会成片漏掉——GFM 的表格信号是表头 + 分隔行，不是首尾那两个字符。

## 2026-11-18 带括号的链接被截成死链，段中图片吐嵌套 `<p>`

**现象：** 两处都来自同一类输入，都在微信里可见：

1. `[维基](https://zh.wikipedia.org/wiki/Rust_(编程语言))` 渲染成 `href="https://zh.wikipedia.org/wiki/Rust_(编程语言"`，并且正文多出一个 `)`——点开是死链。维基百科条目 URL（`Rust_(programming_language)`、`Mercury_(planet)`）大量带成对括号。
2. `文字 ![图](/x.png) 文字` 渲染成 `<p>…文字 <p style="margin:1.5em 0"><img …></p> 文字</p>`——段落里套段落，微信编辑器会把它拆成几块，排版直接散掉。

**根因：** `parse_link()` / `parse_image()` 取目标时都用 `position(|&c| c == ')')`，即「第一个 `)`」。这在纯 URL 上没问题，但 URL 语法允许括号成对出现；一旦 URL 里先出现 `(`，收尾位置就认错了。行内图片那条更直接：`inline_md()` 复用了「整行一张图」的块级样式（外层 `<p>`），可它被调用时外层**已经是** `<p>`——函数只关心自己输出什么，没有关心自己输出到哪。

**修复：** 新增 `destination_end()`，按括号深度配平找真正的收尾 `)`，`\(` / `\)` 视为字面量（`unescape_parens()` 还原）；深度始终不归零时退回「第一个 `)`」的老口径，避免把本来能用的 `/a(b` 变成纯文本。行内图片改为行内 `<img>`（`display:block` 保留视觉，但不再有 `<p>`），`src` / `alt` 与块级图 `render_image_figure()` 一并补上 `html_escape()`——含 `&` 或 `"` 的 URL 以前会把属性截断。

**防复发：** 五条 TDD：成对括号必须留在 `href` 里且 `</a>)` 不得出现；`\(` / `\)` 必须还原；不平衡左括号走老口径；`inline_md` 输出**不含** `<p`；`src` / `alt` 必须转义。另加块级图属性转义用例。受控变异：把 `if depth == 0` 改成永远成立、把行内图片换回 `<p>` 包裹且不转义，三条用例同时变红；恢复（sha256 校验）后 21 条行内用例全绿。真实二进制对同一篇探测稿：`href` 完整、嵌套 `<p>` 消失。

**证据：** `src/markdown/inline.rs`（`destination_end` / `unescape_parens` / `parse_link` / `parse_image` / 行内图片分支）、`src/markdown/plain.rs`（`render_image_figure` 转义）、`src/markdown.rs` 块级图用例。

**文章角度：** 两个 bug 是同一个思维习惯：**只处理自己看到的那一层**。解析 URL 时只看到「第一个 `)`」，没看到「括号是配对的」；渲染行内图片时只看到「图片应该有间距」，没看到「我被谁包着」。写解析器时问一句「这个分隔符真的不可能出现在内容里吗」，写片段渲染函数时问一句「调用我的上下文长什么样」，能挡掉这一整类问题。

## 2026-11-18 嵌套列表被压平成同级，引用里的列表漏出字面 `-` 号

**现象：** 一篇覆盖列表写法的探测稿喂给 `render`，两处都在微信里可见：

1. 顶层 `-` 项加缩进两格的 `-` 子项，渲染出两行 `padding-left:1.2em` 的段落，二级和顶层长得一模一样，读者看不出从属关系；`1.` 父项下的 `1.` / `2.` 子项排成「1. 1. 2. 2.」四个同级序号，像写错编号。
2. `> - 引用里的列表` 在引用卡片里原样输出「- 引用里的列表」，正文出现字面的连字符。

**根因：** 两处都源于「谁负责理解缩进和标记」。列表主循环把 `line.trim()` 交给 `parse_list_item()` / `parse_checklist_item()`，缩进在进入解析器之前就没了——而缩进是列表**唯一**的层级信号，`trim()` 一旦执行，层级信息不可恢复。引用分支更早：`render_blockquote()` 把每行直接丢给 `inline_md()`，而 `-` / `1.` 是块级标记，行内解析器不认识，于是沉默地原样保留。

**修复：** 解析入口改成接收原始行，用 `indent_columns()` 数前导空白（tab 按 4 列对齐），`ListItem` / `ChecklistItem` 带上 `indent`。层级在渲染时用**缩进栈**（`push_indent()`）算：比栈顶深就进一级、浅就弹回——这样 2 空格（`-` 的子项）、3 空格（`1.` 的子项）、4 空格（编辑器把 Tab 展开）三种习惯都只进一级，而不是「缩进 ÷ 固定步长」把 4 空格直接跳过两级。层级封顶三级（`MAX_LIST_DEPTH`），手机端正文窄，再深就把文字挤出可视区。`render_blockquote()` 逐行先认列表标记，命中就渲染成圆点 / 序号，层级用 `&nbsp;&nbsp;` 撑（引用卡片没有悬挂缩进，空 `span` 又会被微信清掉）。

**防复发：** 六条 TDD：二级项 `padding-left` 必须是 2.5em、三空格缩进的有序子项要进级、四级五级都封在 5.1em、4 空格只进一级、引用里不再出现字面 `- 第一条` 且有圆点、普通引用不许长出圆点。受控变异三组：缩进改回按 `trim()` 后的行算 → 4 条变红；引用退回纯 `inline_md` → 2 条变红；删掉 `.min(MAX_LIST_DEPTH)` → 封顶用例变红；恢复（sha256 校验一致）后 13 条全绿。另核对真实文章 `ready/gzh-tools-roundup-2026.md` 修复前后 HTML **逐字节相同**，确认只影响嵌套/引用列表，不波及现有排版。

**证据：** `src/markdown/plain.rs`（`indent_columns` / `push_indent` / `resolve_depths` / `parse_list_item` / `parse_checklist_item` / `render_blockquote` / `LIST_PADDING` / `CHECKLIST_PADDING`）。真实二进制复测同一探测稿：缩进从 `1.2 / 1.2 / 1.2` 变成 `1.2 / 2.5 / 2.5`；引用里两行从字面 `- 引用里的列表` 变成 `• 引用里的列表` + 缩进的 `• 引用里的二级`。

**文章角度：** 缩进不是「多余的空格」，它是列表唯一的层级信号——`trim()` 被调用的那一刻，列表就已经被压平了，后面再想恢复层级不可能。第二处更值得记：`-` 是块级标记，被喂给行内解析器时，行内解析器并没有错，它只是不认识，于是沉默地原样输出。管道两端各自都「做对了」，中间的语义落差就成了读者看到的字面连字符。

## 2026-11-18 链接标题被塞进 href，自动链接被拆成 `<<a href="…&gt;">`

**现象：** 一篇覆盖各种 Markdown 写法的探测稿，两处在微信里都是「点不开 / 看着怪」：

1. `[示例](https://example.com "标题文字")` 渲染成 `href="https://example.com &quot;标题文字&quot;"`——GFM 里这是「URL + 标题」，标题被当成 URL 的一部分，链接直接死。图片同病：`![替](/a.png "图片标题")` 输出 `src="/a.png &quot;图片标题&quot;"`，图片加载不出来。
2. `<https://example.com>` 渲染成 `<<a href="https://example.com&gt;" …>https://example.com&gt;</a>`——正文多一个裸 `<`，`href` 尾巴挂着 `&gt;`。

**根因：** 两处都是「语法标记没有从数据里剥离」。① `parse_link()` / `parse_image()` 把 `(` 与 `)` 之间的**整段**当目标，可 GFM 的目标语法是「URL + 可选标题」两段；括号里出现空白加引号时，实现看不出那是标题。② 自动链接的尖括号在 `inline_md()` 里没有分支：`<` 先按普通字符输出，`i` 前进一格后 `starts_url()` 认出 `https://`，`take_url()` 又不把 `>` 当终止符，于是 `>` 被吞进 URL。

**修复：** 新增 `split_destination()` —— 目标是 `<...>` 形式就剥尖括号并保留内部空格，否则在第一个空白处切掉标题（标题在微信里没有可见价值，`title` 属性会被编辑器剥掉，直接丢弃比留个半死属性干净）。新增 `parse_autolink()`，只在尖括号内以 `http(s)://` 开头且不含空白时成立，输出不带尖括号的链接；`take_url()` 增加 `<` / `>` 终止符，裸 URL 不再吞进 ASCII 尖括号。

**防复发：** 七条 TDD：双引号标题不进 `href` 也不漏进正文、单引号标题同理、图片标题不进 `src` 且整段被消费、自动链接的 `href` 与文字都不带 `&gt;` 且正文无裸 `<`、`<…>` 目标里的空格保留、无标题链接行为不变、`a < b` 这种普通比较不许被当自动链接。受控变异两组：`split_destination()` 原样返回 → 3 条变红；`parse_autolink()` 恒返回 `None` → 自动链接用例变红；恢复（sha256 一致）后 33 条行内用例全绿。真实文章 `ready/gzh-tools-roundup-2026.md` 修复前后 HTML 逐字节相同。

**证据：** `src/markdown/inline.rs`（`split_destination` / `parse_autolink` / `parse_link` / `parse_image` / `take_url`）。真实二进制复测同一探测稿：`href="https://example.com&gt;"` 归零、`<<` 归零、`src="/a.png &quot;` 归零，两条链接的 `href` 都是干净的 `https://example.com`。

**文章角度：** 「括号里就是链接」这个假设，在遇到第一对引号时就不成立了。解析器的失败往往不是崩，而是**把一个合法但更长的语法片段当成单个值**——调用方拿到一个能用的字符串，只是它包含了不该包含的东西，于是错误一路走到用户点不动的那一刻。判断依据要从「我截到了什么」换成「这个语法的完整形状是什么」：目标 = URL + 可选标题，而不是「括号内全部」。

## 2026-11-18 三级强调漏出裸星号，五六级标题把井号印进正文

**现象：** 同一篇探测稿里还剩两处「原始标记漏出」：

1. `***粗斜***` 渲染成 `<strong style="…">*粗斜</strong>*`——正文里多出两个裸 `*`，粗体里还夹着一个。
2. `##### 五级标题` / `###### 六级标题` 整行当正文输出，井号原样印在文章里。

**根因：** 两处都是「判定条件写窄了，且窄掉的那一档没有兜底」。① `inline_md()` 里 `**` 分支排在 `***` 前面，而它找收尾用的是 `windows(2)`：`***粗斜***` 第一个 `**` 命中后，中间是 `*粗斜`，收尾停在倒数第二个 `*`，最后剩一个。② `heading_parts()` 限定 `1..=4` 个 `#`，CommonMark 有六级，五六级直接落空，主循环把它当普通段落。

**修复：** 新增 `***` 分支并排在 `**` 之前（`windows(3)` 找收尾，输出 `<strong><em>` 嵌套）；`heading_parts()` 放宽到 `1..=6`，五六级沿用 h4 样式——微信正文没有第五套小标题层级，降级到 h4 比把井号印给读者正确。七个 `#` 仍是正文（超出 CommonMark 六级）。

**防复发：** 四条 TDD：`***粗斜***` 整体不含裸 `*` 且套上 `<em>` + `<strong>`、句中三级强调同样不漏、五六级标题渲染成 `<h4>` 且不漏井号、七个井号不被当标题。受控变异两组：`***` 分支失效 → 2 条变红；`1..=6` 退回 `1..=4` → 标题用例变红；恢复（sha256 一致）后全绿。真实文章 `ready/gzh-tools-roundup-2026.md` 修复前后 HTML 逐字节相同。

**证据：** `src/markdown/inline.rs`（`***` 分支）、`src/markdown/plain.rs`（`heading_parts`）。真实二进制复测同一探测稿：裸 `*` 计数 0、`#####` 计数 0，输出 `<strong style="color: #1a1a1a;"><em>粗斜</em></strong>`。

**文章角度：** 解析器最危险的形态不是「报错」，而是「认错了一个更短的前缀」——`**` 合法、`***` 也合法，先匹配短的那个不会失败，只会把剩下的那个字符留成噪音。分支顺序本身就是语法优先级，写的时候要按「最长匹配优先」排。另一处是同一件事的另一面：判定范围写窄了（只认四级标题），窄掉的输入不会报错，会静默降级成正文——凡是「有限枚举」的判定，都得给超出枚举的那一档一个明确归宿。

## 2026-11-18 `init` 生成的配置读不回来，新用户第一次 `render` 就报 invalid theme name（v0.4.14 因此撤包）

**现象：** v0.4.14 发版构建跑到 macOS / Linux 的打包 smoke（`init` → `new` → `render`）时整批失败：

```text
Error: invalid theme name: "default" # default | warm | dark | ...
```

而这条错误消息自己列出的第一个合法值就是 `default`。本地复现：`moonpub init --yes` 之后 `moonpub render`，退出码 1。

**根因：** 配置解析是手写的极简 TOML。`split_toml_pair()` 只在「整行以引号结尾」时才去引号：

```rust
let value = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(rest);
```

而 `init` 生成的配置自带行尾说明：`theme = "default" # default | warm | ...`。整行以 `gruvbox` 结尾，`strip_suffix('"')` 失败 → `unwrap_or(rest)` 把 `"default" # default | ...` 整段当成值。同一个坑还埋着 `auth_method = "appsecret" # ...` 与 `variant = "community" # ...`。

这个脏值此前**一直存在**，只是被「未知主题静默回落默认」盖住了；本轮把主题名收成有限枚举、未知名直接报错，脏值立刻变成硬失败。而 `init` 的测试只断言「文件内容包含 `theme = "default"`」——从来没把写出来的配置读回来跑一遍。

**修复：** 新增 `parse_toml_value()`：引号字符串读到配对的收尾引号为止（`\"` 不算收尾，引号里的 `#` 也不是注释），未加引号的值在第一个空格加 `#` 处截断，引号没闭合时退回原样。

**防复发：** 五条单元用例（行尾注释 / 未加引号的布尔 + 注释 / 引号内的 `#` / 转义引号 / 示例配置回读后主题合法）＋ 新增 `tests/first_run_contract.rs` 两条进程级契约：`init --yes` 后 `render` 必须退出 0 且产出 HTML；`check --json` 的 `effective_theme` 必须是 `default`。受控变异两组：退回旧解析 → 5 条单元 + 2 条契约全红；无条件在第一个 `#` 处截断（吃掉引号内的 `#`）→ 4 条红；恢复（sha256 一致）后全绿。这条链路以前只在 `release.yml` 的打包 smoke 里跑，等于「构建到一半才发现」——现在它跑在每次 PR 的 `test` job 里。

**证据：** `src/config.rs`（`parse_toml_value` / `split_toml_pair`）、`tests/first_run_contract.rs`；v0.4.14 的 release run 44234295565 中 linux-arm64 job 的 smoke 失败日志；本地 `init --yes` + `render` 复现与修复后退出码 0。

**文章角度：** 这是「静默兜底」的教科书案例：脏值存在了很久，因为下游有个「认不出来就用默认」的兜底，于是没人发现解析器从来没真正工作过。一旦把兜底换成显式报错，问题立刻浮出水面——**报错不是 bug，报错是把 bug 暴露出来的那一步**。真正的教训在第二层：任何「自己写出来的文件」，测试必须把它读回来跑一遍；只断言写入内容包含某个字符串，等于只验证了 `format!`，没验证解析器。

## 2026-11-18 引用块里的块级结构整类降级：嵌套引用漏 `>`、代码块吞掉语言标记、标题漏井号

**现象：** 一篇专测引用的探测稿，四处同时出问题：

1. `> > 内层一句话` 渲染成「外层一句话。> 内层一句话。」——内层那个 `>` 原样印进正文。
2. `> ```js` 包着的代码块变成行内代码，且语言标记被拼进代码正文：`` `jsconst a = 1;` ``。
3. `> ## 小标题` 把 `## 小标题` 当正文输出。
4. `>无空格引用`（CommonMark 合法）整行不被识别，字面 `>` 留在正文；引用里的空引用行 `>` 被整行丢掉，两段挤成一段。

**根因：** `render_blockquote()` 把引用正文当成「一串行内文本」处理——逐行 `inline_md()`，再拿 `<br>` 拼起来。于是引用里任何**块级**结构都没有解析器：`>` 不是行内标记，沉默保留；` ``` ` 不是行内标记，进 `inline_md()` 后只有反引号分支命中，语言标记与代码被拼成一个行内代码；`##` 同理。上一轮只给列表打了补丁（在引用里手写圆点 / 序号），于是「引用里有一套半套 Markdown」——列性能渲染，其余照旧漏。`strip_prefix("> ")` 又要求 `>` 后必须有空格，`>引用` 直接不成引用。

**修复：** 引用正文含块级结构时不再自己渲染，而是**剥掉一层 `>` 后交回 `render_markdown_segment()` 递归渲染**——嵌套引用、代码块、标题、列表、表格一次性全部由同一个块解析器负责，引用里不再有第二套语法。纯文字引用（无块级标记、无空行）仍走「逐行 `inline_md` + `<br>`」快路径，保住现有紧凑排版。新增 `strip_quote_marker()`：`>` 后空格可选、只剥一层；引用里的空引用行保留成空行，交回引用渲染器作段落分隔。

**防复发：** 五条 TDD：嵌套引用卡片数 ≥ 2 且可见文本不含字面 `> 内层`、引用里的代码块必须出现 `font-family:Menlo` 且不含 `jsconst`、引用里的标题必须渲成 `<h2>`/`<h3>`/`<h4>` 且不含 `## 小标题`、`>无空格引用` 必须被识别、引用里两段必须产出两个 `<p>`。测试里补了 `visible_text()` 去标签工具——第一版实现把「紧跟在标签后的字面 `>`」也当标签收尾吃掉了，导致「`>` 漏进正文」的断言永远抓不住，受控变异时才发现。三组受控变异：引用正文退回逐行 `inline_md` → 6 条红（含列表两条）；`strip_quote_marker` 要求 `>` 后必须有空格 → 2 条红；空引用行继续被丢掉 → 1 条红；恢复（sha256 一致）后 10 条全绿。

**证据：** `src/markdown/plain.rs`（`strip_quote_marker` / `quote_body_needs_blocks` / `render_blockquote` / 引用行累积分支）。真实二进制复测同一探测稿：字面 `>` 残留 0、`## 引用里的标题` 残留 0、`font-family:Menlo` 出现、`jsconst` 消失，引用卡片 5 个（嵌套那处渲成两层）。全仓库 82 篇 md 语料修复前后对比：只有 `docs/USER_ONBOARDING.md` 与 `_ZH` 两篇输出变化——源文件用 `>` 空行分成两段，此前被 `<br>` 拼成一段，现在正确分成两个 `<p>`。

**文章角度：** 这是「为修一个症状而长出一套平行实现」的典型：列表漏 `-` 号时，最省事的修法是在引用里手写一遍圆点和序号；可那样一来引用就有了一套自己的、只有一半的 Markdown，剩下的语法继续沉默漏出。正确的判断是问「这个容器里到底允许哪些块」，答案是「全部」——那就把正文交回同一个解析器，而不是在容器里再写一个。第 4 条是同一件事的另一面：`>` 后必须带空格这种「比规范更严」的判定，会把合法输入整类挡在外面；判定比规范严，输入就会在判定之外安静地变成正文。

## 2026-11-18 引用式链接：定义行被印成正文，`[文字][标签]` 从来没被解析过

**症状：** 渲染仓库自己的 `CODE_OF_CONDUCT.md`，一句话里同时露出两个缺陷：`This Code of Conduct is adapted from the [Contributor Covenant][homepage],` 把标记原样留在段落里（完全没有链接），文末的 `[homepage]: https://www.contributor-covenant.org` 变成一整段正文，里面的裸 URL 还被自动链接成「可点的正文」。

**根因：** 行内层只认一种链接写法 `[文字](url)`。引用式链接是**两段式**结构——正文里的标记 + 文档任意位置的定义行——而整条链路没有任何一步去收第二段。于是标记落进「认不出来」的分支、方括号照原样输出，定义行对块解析器来说只是又一行普通 Markdown：它变成段落，里面的裸 URL 又触发了自动链接。这个语法的两半都被当成内容渲染了。

**修复：** 在 `render_markdown_segment()` 入口加一道前置扫描。`collect_link_refs()` 走一遍本段，把每个 `[标签]: url` 行从正文里摘走、建一张 `LinkRefs` 表，块解析器此后只看见正文。`parse_link()` 补齐了另外三种形态——`[文字][标签]`、`[文字][]`（折叠式：文字自己就是标签）、`[标签]`（简写）——并到表里查目标。查询是**有条件的**：标签没定义就返回 `None`、方括号原样保留，所以正文里的 `[0]`、`[x]` 不会被「长得像」的语法吃掉。标签比对统一走 `normalize_label()`：大小写不敏感、内部连续空白折叠成一个空格，这是 CommonMark 的口径，否则 `[Homepage]` 与 `[homepage]` 会安静地配不上。定义表必须递归带下去，引用块里的 `> 见[文档]` 才能用到块外写的定义，本段自己的定义优先于外层同名定义。

**防复发：** 先写 10 条 TDD 再动手：定义行不产出正文；完整式 / 折叠式 / 简写三种都解析；未定义标签保持字面；标签忽略大小写与多余空格；代码围栏里的定义原样保留；引用块能继承外层定义表；引用式图片能解析；外加 `CODE_OF_CONDUCT` 真实两行摘录。其中一条断言被受控变异证明是弱的，必须换掉：`!visible_text.contains("[homepage]")` 在把缺陷改回来后依然绿——因为定义进了表之后，裸写的 `[homepage]` 会被简写引用解析成链接，**方括号本身消失了**，断言再也看不见它。真正能抓住定义行的是数段落元素（`<p` 出现次数 == 1）。三组受控变异：定义行留在正文 → 2 条红；`normalize_label` 退化成精确匹配 → 恰好 1 条红；关掉简写解析 → 2 条红。恢复后（sha256 校验一致，并 `touch` 刷新 mtime 防止 Cargo 复用旧目标文件）12 条全绿。

**证据：** `src/markdown/plain.rs`（`collect_link_refs` / `parse_link_definition` / `render_segment_with_refs` / 逐层传递 `LinkRefs`）、`src/markdown/inline.rs`（`parse_link` / `parse_image` / `normalize_label`）。真实二进制渲染 `CODE_OF_CONDUCT.md`：那句署名现在产出 `<a href="https://www.contributor-covenant.org">Contributor Covenant</a>`，定义行彻底消失。全语料回归 536 篇 md（仓库 + 一棵 `node_modules` 树当额外输入）：只有 2 篇变化，且都属正确修复。

**文章角度：** 链接定义是**关于文档的数据**，不是文档里的文字；解析器没地方放数据，就只能把它当文字。更有意思的是二阶效应：定义一旦能查，全文每一个方括号对都多出一种可能含义，所以这条修复必须加「标签真的存在」这个闸门。任何语法一旦变成有状态的，爆炸半径就是所有原本「同样字符但含义惰性」的位置。

## 2026-11-18 链接文字在第一个 `]` 处被截断，`[![徽章][图]][链接]` 渲染成乱码

**症状：** 这条不是用户报的，是给引用式链接做全语料对比时抓出来的。`obsidian-plugin/node_modules/moment/README.md` 从字面 `[![NPM version][npm-version-image]][npm-url]` 变成 `<a href="…v.svg">![NPM version</a>]<a>npm-url</a>`——比修复前更糟：锚点指向了**徽章图片**的地址，残留的 `]`、`![` 和第二个锚点撒进段落。同一形态在语料里另有 4 篇 README（typescript、两个 codemirror 包）；而行内变体 `[![a](x.png)](https://x)` 在本轮动手**之前**就已经同样坏掉了。

**根因：** `parse_link()` 用 `position(|&c| c == ']')` 找链接文字的结尾——也就是**第一个** `]`。但链接文字里允许再套一层方括号，而「可点击徽章」这个惯用法 `[![alt][img]][url]` 正是把图片套在链接里，第一个 `]` 属于图片。文字被截成 `![NPM version`，剩下的大半截被当成互不相关的行内语法重新解析。这个缺陷一直存在，只是此前不可见：引用式链接不通时，整个构造渲染成惰性字面文本，看起来像「还不支持」，而不是「算错了」。

**修复：** 抽一个共用的 `matching_bracket(chars, open)`：从 `[` 出发数嵌套层数、把 `\]` 当字面量，返回配对的 `]`。`parse_link()` 与 `parse_image()` 都改用它，于是链接文字是完整的嵌套构造，再交回 `inline_md` 渲染——内层图片走同一张引用表。输出现在是正确的 `<a href="链接"><img src="徽章" alt="alt"></a>`。

**防复发：** 两条 TDD，先红后绿：引用式 `[![NPM version][img]][url]` 必须产出 `href` 指向**链接**目标、`src` 指向**徽章**地址，且可见文本里不留 `][`；行内式必须同时保住外层 `href` 与内层 `src`。第三道检查是全语料——536 篇修复前后逐字节对比，4 篇徽章 README 现在都渲染成正确的嵌套锚点。

**文章角度：** 这个项目最便宜的模糊测试就是「把自家语料渲染两遍再 diff」。这个缺陷对特性自己的测试套件不可见，对本轮瞄着的那篇文件也不可见，只因为多问了一句「还有别的东西变了吗」才浮出来。更深一层：给语法加特性，等于**重新启用一批原本惰性的代码路径**。`[![a][b]][c]` 一直有这个问题，但在整个构造只是纯文本时没人看得见。一个语法开始工作之后，要回头重查旁边的解析代码——缺陷就睡在那里，等着这个特性把它变成可达。

## 2026-11-18 `status` 打印的文件名，它自己的 `render` 不认

**症状：** 全新的工作区、一篇文章、三条命令，第三条就失败了。`moonpub new "我的第一篇文章"` 建出 `Articles/drafts/我的第一篇文章.md`；`moonpub status` 把它列为 `我的第一篇文章.md`；把这一行原样粘回去 `moonpub render 我的第一篇文章.md`，得到 `Error: /…/我的第一篇文章.md: No such file or directory (os error 2)`。去掉扩展名也不行——`article path must point to a .md file`。**工具印出来的名字，不是工具自己的合法参数。** 另一个死胡同是空工作区：三行 `(empty)`、退出码 0、不给任何下一步提示。

**根因：** 两份清单各自长大了。`status --json` 的下一步判断格式化出的是 `Articles/drafts/{file}`——一个可用的路径；而人类看的 `format_status()` 只打印 `file.file`。同一段四分支的「下一步」逻辑还存在两份（`status_json()` 与 `next_workspace_action()`），逐字相同，所以没人注意到第三个使用者——文本输出——写在这两者之前，既没拿到路径前缀，也没拿到 `next:` 行。文本视图被当成了装饰，而不是接口。

**修复：** `format_status()` 每一行打印 `Articles/<stage>/<file>`，状态标注（`[rendered] ok`）排在路径之后，保证「第一个空白前的 token」永远是合法参数；末尾补上和 `workspace` 同款的 `next:` / `step:`。重复判断收敛进 `crate::status::next_action()`，`status` 文本、`workspace` 文本、`status --json` 三处共用——一个判断，三个出口。空工作区现在以 `next: moonpub new "你的第一篇文章"` 收尾，而不是三行 `(empty)`。

**防复发：** 两条 TDD。重要的是**往返测试**：解析自己打印的清单，取每行第一个 token，喂回 `check_article()`——工具读不了自己的输出就变红。第二条断言空工作区带 `next: moonpub new`。受控变异：去掉路径前缀，恰好往返测试红；去掉 `next:` 行，恰好空工作区测试红；两次恢复都用 sha256 校验。README 的 30 秒命令块不再靠读起来像对的，而是在真实临时目录里逐条跑通（中英文 slug 各一遍）。

**文章角度：** CLI 的输出**就是**它的 API——只要有人（或 agent）复制一行去执行，装饰就已经变成契约。`status --json` 早就正确，却对看着终端的人无用；机器比它的用户掌握更多信息。可推广的检查很便宜：**把自己打印的东西解析回来，喂进自己的入口。** 一个吃不下自己输出的命令不算做完，表格再好看也不算。

**证据：** `src/status.rs`（`next_action`、`format_status`、`status_text_prints_paths_that_are_valid_arguments`、`status_text_gives_next_step_when_workspace_is_empty`）、`src/protocol/workspace.rs`（两处调用点收敛到 `next_action`）。真实二进制：空工作区以 `next: moonpub new "你的第一篇文章"` 收尾；`new` 之后清单打印的 `Articles/drafts/我的第一篇文章.md` 原样粘进 `render` 成功。852 → 854 个测试，覆盖率 79.08%。

## 2026-11-18 推荐的下一步，是个只读的死胡同

**症状：** `moonpub new` 之后，`status` 用 `next: moonpub check Articles/drafts/x.md` 收尾。照着跑，回四行结果加一句 `publishable: no`，然后结束——退出码 0，没有任何建议。**两跳，零进展。** 而同一个包上 `check --json` 返回的 `next_command` 是 `moonpub render …`：机器知道该干什么，坐在终端前的人不知道。链条还断在另外两处：`moonpub new` 只打印 `created <path>`，`moonpub render` 只打印 `rendered` 和两个文件路径——新手最先跑的两条命令，偏偏是唯一不说下一步的两条。

**根因：** 把「检查」当成了「推进」。`status` 挑出第一篇草稿就推 `check`，因为那是最安全的只读命令——可只读命令推不动工作区，推荐它只是把死胡同往后挪一跳。推荐逻辑也根本不知道这篇文章有没有渲染过：`status` 只能看见 `.moonpub/status.jsonl`，它可能不存在（`new` 不往里写）、也可能过期，而真正的事实只是 `<slug>.html` 在不在。另一头，`check` 的文本报告把 `publishable: no` 当最后一行就收尾，丢掉了 `check --json` 早就在跑的四分支判断——正是 `status` 那边刚消灭掉的「文本与 JSON 分家」。

**修复：** `StatusFileEntry` 增加 `has_html`，从文件系统取，不看状态日志；未渲染的草稿推 `moonpub render`，已渲染的仍推 `check`。文章包的四分支判断收进 `ArticleBundle::next_step()`，文本报告与 `check --json` 共用。`new` 以 `next: moonpub render …` 收尾，`render` 以 `next: moonpub preview …` 收尾，`preview`（早就有 `next:` 却没有 `step:`）补齐。整条上手链现在是 `new` → `render` → `preview` → `push`，每一跳都点名下一跳。

**防复发：** 三条 TDD：未渲染推 `render`、渲染后推 `check`（两次断言之间真的建出 `.html`）；包报告缺 `draft.json` 时说 `render`，齐全之后说 `push`；`new` 与 `render` 的输出必须包含各自的后续命令。受控变异：去掉包报告里的 next 行，恰好两条报告测试红；忽略 `has_html`，恰好草稿推荐那条红；同时去掉 `new`/`render` 的 next 行，恰好这两条红。恢复后 sha256 一致。最后用 release 二进制在临时工作区把整条链走了一遍，每条命令都是从上一条的 `next:` 里抄下来的。

**文章角度：** 推荐是一种承诺。判断一个「下一步」不能问「这条命令安全吗」，要问 **「跑完它，世界动了吗」**——只读检查是好的审阅工具，却是糟糕的下一步。第二个更便宜的追问：给人类看的那个出口，和给机器读的那个出口，取的是同一处数据吗？这里的 JSON 已经正确了好几个月，而三条文本命令一直扣着不说。

## 2026-11-18 缺微信凭据：报错只说缺什么，`doctor` 根本不看凭据

**症状：** 新手走完 `init → new → render → preview`，第一次 `push` 只得到一行 `Error: missing env var: WECHAT_APPID`——没说这值在哪、去哪拿，也没提还有一条完全不需要 AppSecret 的 cookie 通道。`push --json` 的 `next_step` 指向 `moonpub doctor`，而 `doctor` 从头到尾不看凭据（它自己的 `first_check` 还写着「环境变量来源（env > .env > toml）」）。同一份工作区、同一个 `WECHAT_AUTH_METHOD=COOKIE`，`ship` 走 cookie 通道，`push` 却退回 appsecret 要 AppSecret；等 toml 里出现 `auth_method = "appsecret"`（`init` 的默认值），`WECHAT_AUTH_METHOD=cookie` 被直接忽略。

**根因：** 三条路各自为政。① 错误只承担「报事实」，不承担「给出路」，而这一步恰好是用户唯一必须去机器之外取东西的环节。② `doctor` 把自己定义成「本地就绪检查」，却没把凭据算进「就绪」。③ auth_method 的判定写了两份：`push` 是 `cfg.wechat_auth_method.or_else(env)` 加 `== "cookie"`（toml 优先、区分大小写），`ship` 是 env 优先加 `eq_ignore_ascii_case`。同一份环境给出相反结论，用户只能靠试。

**修复：** 判定收进 `Config::is_cookie_auth(env)`（非空 env 覆盖 toml、大小写不敏感、两端空白不算），`push` 与 `ship` 共用。`MissingEnvVar` 在事实行之后固定给两条可照抄的路：cookie 通道（`moonpub login`，然后 `WECHAT_AUTH_METHOD=cookie moonpub push <article.md>`）与 AppSecret（微信后台 → 开发 → 基本配置，两行写进 `.env`）；不是微信变量的只补一句 set it in your shell or .env，不套用微信教程。`doctor` 增加 `wechat_auth:` 行（文本，以及 `doctor/v1` 的 `wechat_auth` 字段），说明 `push` 会走哪条通道、缺哪个变量、两条出路各是什么。

**防复发：** 单测锁四件事：toml 写 appsecret 时 env 的 cookie 必须赢；`COOKIE`、前后带空白的 `Cookie`、`cookie` 三者等价；env 为空回落 toml，两处都没写就是 appsecret；`wechat_auth_status_with` 四个分支全覆盖（缺两个 / 缺 secret / 缺 appid / 齐全，含「toml 里的 appid 算数、纯空白不算」）。`doctor` 这一行只陈述事实、刻意不加 warning：warning 条数取决于跑命令的机器有没有设环境变量，同一份工作区会在不同机器上打印出不同结构，测试也会在别人电脑上变红。release 二进制复测：无凭据 `push` 打印两条路；`WECHAT_AUTH_METHOD=COOKIE` + toml appsecret 现在走 cookie 并提示 `moonpub login`；`doctor` 三种状态分别打印 missing / ready / cookie。

**证据：** `src/config.rs`（`Config::is_cookie_auth` 及四条测试）、`src/push.rs`（改为调用同一判定）、`src/ship.rs`（同一判定，删掉重复实现）、`src/error.rs`（`missing_env_var_hint` 及两条测试）、`src/app.rs`（`wechat_auth_status` / `wechat_auth_status_with` 及两条测试）、`src/protocol/doctor.rs`（文本与 JSON 的 `wechat_auth`，两条测试）。真实二进制在 `/tmp/mp_cfg`：无凭据 `push` 打印两条路；`WECHAT_AUTH_METHOD=COOKIE` + toml appsecret 走到 cookie 会话错误；`doctor` 分别打印 `missing WECHAT_APPID + WECHAT_SECRET` / `ready` / `cookie`。测试 859 → 868。

**文章角度：** 「缺什么」是事实，「怎么补」才是帮助。一个错误信息如果在用户唯一无法自己解决的环节上只报事实，它就是把门锁上再把钥匙藏起来。更值得警惕的是第二层：给机器看的 `next_step` 指向的命令，自己也不知道答案——推荐一处，就得让那处真的能回答。

## 2026-11-18 cookie 模式没覆盖的命令，被缺凭据提示当成了出路

**症状：** 上一轮给 `AppError::MissingEnvVar` 加了「两条路」提示之后，`cookie mode (no AppSecret)` 这句出现在**每一个**缺凭据的失败里。可是 cookie 通道只实现了 `push` / `ship` / `delete-draft` 三件事（`push_browser` 里有建草稿与删草稿的封装，没有列表与改草稿的）。于是 cookie 用户跑 `list-drafts` 得到的是同一句「缺 WECHAT_APPID」，照着提示 `moonpub login` + `WECHAT_AUTH_METHOD=cookie` 再跑，还是同一句——**提示把他送回起点，命令却始终没跑成**。`update-draft` 更刺眼：它在 cookie 模式下的正确做法明明是 `moonpub push --render`（同样走 cookie、会重建草稿），报错却只字未提。

**根因：** 提示把「有一条不需要 AppSecret 的路」当成了通用事实，而它其实只是**部分命令**的事实。范围没有单一来源：文案里写死一个 `moonpub push` 的例子，读的人自然会把「cookie 能用」推广到当前这条命令上；代码里也没有任何地方记录「哪些命令支持 cookie」，因为支持与否是散在 `push_browser` 的函数名里的。同类毛病在项目里有过先例：`workflow-registry` 的 `safe_commands` 就是因为清单漂移才被测试锁住。

**修复：** 新增 `config::COOKIE_AUTH_COMMANDS = ["push", "ship", "delete-draft"]` 作为唯一事实，缺凭据提示、错误文案、文档都从它取；并新增 `cookie_auth_unsupported` 错误码：cookie 模式下跑没有实现的命令（`list-drafts` / `update-draft`）时，直接说「cookie 不覆盖这条命令」、「cookie 覆盖哪些」，再给一条真正能推进的替代（`update-draft` → `moonpub push <md> --render` 并说明 media_id 会变；`list-drafts` → `moonpub status` 看本地）。判定收进 `cookie_mode_block(appsecret_ready, is_cookie_auth)`：只有「选了 cookie 且没有 appsecret 凭据」才拦；凭据齐全时照旧走 appsecret（cookie 只是没实现，不是禁用），两样都没有且非 cookie 时仍交给 `MissingEnvVar` 报缺哪个变量。顺带把 `update-draft` 里第三份 appid/secret 读取删掉，改调 `wechat_client(cfg)`。

**防复发：** 五条断言各锁一面：① 提示里的覆盖范围必须等于 `COOKIE_AUTH_COMMANDS.join(" / ")`（写死文案就会红）；② 常量里的命令必须在 `help` 注册表里（防改名漂移）；③ `list-drafts` / `update-draft` **不得**出现在常量里（没实现就不许承诺）；④ `cookie_mode_block` 四个分支（cookie 缺凭据拦、cookie 有凭据放、appsecret 缺凭据放、都不是放）；⑤ `tests/json_error_contract.rs` 在真实二进制上跑两条命令，断言 `error.code == cookie_auth_unsupported`、`next_step` 是可执行命令、stderr 里有同一句话。受控变异：把 `list-drafts` 加进常量 → ③ 红；`cookie_mode_block` 退回 `is_cookie_auth` → ④ 红且 ⑤ 红（凭据齐全时也被拦）。

**证据：** `src/config.rs`（`COOKIE_AUTH_COMMANDS`、`appsecret_parts_from` / `appsecret_ready` / `cookie_auth_from_env` 及四条测试）、`src/push.rs`（`ensure_cookie_mode_can_run` / `cookie_mode_block` / `shell_quote`、`update_draft` 与 `list_drafts` 入口）、`src/error.rs`（`CookieAuthUnsupported`、提示中的覆盖范围）、`src/protocol/error.rs`（注册表第 25 个码、`classify` 分支）、`tests/json_error_contract.rs`。真实二进制（`/tmp/mp_cfg2`）：cookie 模式 `list-drafts` → `cookie mode does not cover \`list-drafts\``，`update-draft` → 附 `moonpub push /private/tmp/.../Auth-precedence-probe.md --render`；appsecret 模式缺凭据仍然是「缺 WECHAT_SECRET + 两条路」。

**文章角度：** 提示比错误更危险，因为人会照做。写「有一条路」时必须同时写清它通向哪里——范围不是措辞细节，而是承诺的边界。

## 2026-11-18 回退到一条跑不起来的通道，把真实原因也一起删掉了

**症状：** cookie 模式下 `delete-draft 2247483648` 输出两行，然后报了一个毫不相干的错误：

```
  ⚠ cookie 会话删除失败 (WeChat cookie session not ready: session.json 不存在，cookie 模式无法删除草稿
  run 'moonpub login' to scan the QR code, then retry push (cookie mode bypasses the IP whitelist))，回退 appsecret 通道
Error: missing env var: WECHAT_SECRET
  two ways forward:
    cookie mode (no AppSecret, covers push / ship / delete-draft): run `moonpub login`, then `WECHAT_AUTH_METHOD=cookie moonpub push <article.md>`
```

三个毛病叠在一起：① 真实原因（登录态没就绪）被后面那句「缺 WECHAT_SECRET」盖掉，`error.code` 也跟着撒谎（JSON 里是 `missing_env_var`）；② 那句提示的出路正是**刚刚失败**的 cookie 通道——闭环；③ 提示里写死 `moonpub push <article.md>`，而用户要删草稿，照着做只会多出一篇。同一个函数在 appsecret 模式下还会**每删一次**都打印一段用户从没选过的通道的警告，且因为把多行错误塞进括号，整句被截断成「半句英文半句中文 + retry push」。

**根因：** 回退（fallback）被写成了无条件动作。`delete_draft` 先试 cookie、失败就打一行警告、然后走 appsecret——可 appsecret 也需要凭据，凭据缺失时它唯一能做的就是把 cookie 的失败原因替换成「缺变量」。回退本身没检查「退过去的那条路能不能跑」，于是它退进了一个更没信息量的错误。另外两处文案各自写死了命令名：`CookieSessionRequired` 的模板固定 `retry push`，`MissingEnvVar` 的提示固定 `moonpub push <article.md>`——同一个模板被 `push` / `ship` / `delete-draft` 三条命令共用，模板里写死任何一条都会误导另外两条。

**修复：** ① 判定抽成 `cookie_delete_outcome(appsecret_ready, cookie_selected)` 三态：appsecret 能跑就回退（只有用户自己选了 cookie 才提示，否则这是他没选过的通道）；appsecret 跑不了且用户选了 cookie 就把 cookie 的真实错误原样抛出来（`cookie_session_required`，重试命令是 `moonpub delete-draft <id>`）；appsecret 跑不了且用户没选 cookie 就继续交给 `MissingEnvVar`（那才是这个模式下的实情）。② 警告只取错误第一行（`first_line`）：多行错误塞进括号会把整句截断，读者看到的只会是半句英文半句中文。③ `CookieSessionRequired` 增加 `retry` 字段，由调用现场填（`push`/`ship` 填 `moonpub push <路径>`，`delete-draft` 填 `moonpub delete-draft <id>`）。④ 缺凭据提示改成不点名任何命令：「`moonpub login` 一次，把 `WECHAT_AUTH_METHOD=cookie` 写进 `.env`，再重跑这条命令」——`.env` 在启动时会被读成环境变量，所以这句话对每条命令都成立。⑤ 非数字 id 只能走 AppSecret，凭据也缺时直接说清两条出路，不再绕回缺变量提示。

**防复发：** ① `cookie_delete_outcome` 四个分支各一条断言（有凭据×选没选 cookie / 没凭据×选没选 cookie）；② `first_line` 只留第一行；③ 错误文案测试断言 `then: moonpub delete-draft 2247483648` 且**不含** `moonpub push`、不含 `retry push`；④ 提示测试遍历 `push` / `ship` / `delete-draft` 三个命令名，断言一个都不出现，并断言出现「run this command again」；⑤ `tests/json_error_contract.rs` 用真实二进制跑 `--json delete-draft`（`HOME` 指向临时目录，保证既找不到真实登录态也不碰跑测试那台机器），断言 `error.code == cookie_session_required`、`next_step == moonpub login`、消息里带正确的重试命令、stderr 既没有 `missing env var` 也没有「改用 AppSecret 通道」。受控变异：把 `cookie_delete_outcome` 改回无条件 `Fallback { warn: true }` → ① 与 ⑤ 红；把 `first_line` 换成 `&err.to_string()` → ② 红；重试命令改回写死 `moonpub push` → ③ 红。

**证据：** `src/push.rs`（`delete_draft`、`CookieDeleteOutcome` / `cookie_delete_outcome` / `first_line` 及三条测试）、`src/error.rs`（`CookieSessionRequired { retry }`、`missing_env_var_hint` 改命令无关并加两条测试）、`src/push_browser.rs`（七处构造改带 `retry`，`build_cookie_header` 传入重试命令）、`src/protocol/error.rs`、`tests/json_error_contract.rs`、`src/help.rs`。真实二进制（`/tmp/mp_del`）：cookie 模式无凭据 → `WeChat cookie session not ready … then: moonpub delete-draft 2247483648`；appsecret 模式有凭据 → 一行警告都没有，直接走 AppSecret；cookie 模式有凭据 → 一行警告 + AppSecret；`.env` 里写 `WECHAT_AUTH_METHOD=cookie` 确认会被读到。全量 875 → 880 passed。

**文章角度：** 回退是唯一一种会**销毁证据**的错误处理方式：它把 A 的失败改写成 B 的失败，而 B 失败的原因往往与问题无关。回退之前先问一句「退过去那条路，现在跑得起来吗」；跑不起来就别退，把 A 的原话交给用户。

## 2026-11-18 参数写错一个字，诊断却指向整条通道

**症状：** `moonpub delete-draft R1LkThumb`（把素材 id 当成了草稿 id）在 cookie 模式下报：

```
Error: push failed: cookie 会话只能删数字 AppMsgId，`R1LkThumb` 不是；appsecret 凭据又缺失 —— …
```

`--json` 里三处全错：`error.code` 是 `push_failed`；`error.first_check` 是「先跑 `moonpub wechat-health`：区分凭证/IP 白名单/登录态」；`next_step` 是 `moonpub wechat-health`；连 `error.lesson` 都给了一条「微信 IP 白名单失败可能来自公网出口漂移」。也就是说，用户只是把 id 抄错了，却被系统送去排查一条完全健康的通道——查完当然什么也查不到。

**根因：** `PushFailed` 被当成了「微信侧做不了」的通用桶。它确实能装下「接口返回错误」，但这次根本没有请求发出去，问题在参数。错误码不是标签，它带着一整套诊断：`first_check`（先查什么）、`lesson`（这个坑踩过吗）、`next_step`（下一步做什么）。桶越大，指错路的概率越高——`push_failed` 的这三样全是通道视角的，装参数错误必然指错。同一处还有第二个浪费：`delete_draft_cookie_session` 的数字校验在**启动浏览器之后**才可能触发（实际调用方已提前拦过，成了不可达分支），而如果真从那条路进来，用户会先等一个 Chrome 起来。

**修复：** 新增 `AppError::InvalidMediaId { media_id, reason }` 与 `invalid_media_id` 码（注册表第 26 个）。消息第一行只点名字面量（形如 `invalid media_id: R1LkThumb`），第二行说清 id 从哪来（`moonpub push` 输出的 `media_id:`、或 `moonpub list-drafts`），第三行说本次的具体限制（cookie 只认数字 AppMsgId / 没有 AppSecret 凭据时可去后台删）。`first_check` 改成「先确认 id 来源」，`next_step` 是 `moonpub help delete-draft`——参数错误能推进的动作只有一个，就是看清用法；`lesson` 不登记（`push_failed` 那条白名单教训与参数无关，注册了就是误导）。`push_browser::delete_draft_cookie_session` 的入口校验改用同一个码，并把校验留在启动浏览器之前。

**防复发：** ① 错误文案测试：第一行等于 ``invalid media_id: `R1LkThumb` ``、不以 `push failed` 开头、含 `moonpub list-drafts`、总行数 ≤ 3（参数错误必须短）。② `tests/json_error_contract.rs` 真实二进制跑 `--json delete-draft R1LkThumb`：`error.code == invalid_media_id`、`next_step == moonpub help delete-draft`、`first_check` 不含 `wechat-health`、`lesson` 为空（这条最关键：它锁的是「不要给参数错误挂通道教训」）。③ `push_browser::tests`：直接调 `delete_draft_cookie_session("R1LkThumb")` 断言返回 `InvalidMediaId` 而不是 `PushFailed`——不启浏览器即可完成，也证明确实是早退。受控变异：把 `reason` 换成 `"push failed: …"` → ① 红；把 `classify` 改回 `PushFailed` → ② 红（`first_check` 与 `next_step` 两处同时暴露）；把 `delete_draft_cookie_session` 的守卫挪进 `block_on` 之后 → ③ 仍绿（它只看返回值），说明这条测试锁的是「返回什么错误」，而「不启浏览器」要靠代码位置保证——两者一起才完整。

**证据：** `src/error.rs`（`InvalidMediaId` 与文案测试）、`src/protocol/error.rs`（`ErrorCode::InvalidMediaId`、`ALL` 26、`as_str` / `summary` / `example_next_step` / `first_check` / `classify` / `all_failures`）、`src/push.rs`（非数字且无凭据的分支）、`src/push_browser.rs`（入口校验 + 单元测试）、`tests/json_error_contract.rs`。真实二进制（`/tmp/mp_chain`）：`delete-draft R1LkThumb` 文本三行、`--json` 的 `code` 为 `invalid_media_id`、`next_step` 为 `moonpub help delete-draft`、`lesson` 字段省略。

**文章角度：** 错误码是给人指路的，桶越大越容易指错。判断标准很朴素：这个码的 `first_check` 和 `next_step`，与用户实际做错的事有关系吗？没有就说明码选错了，而不是文案没写清。

## 2026-11-19 转义不是一件事：HTML、CSS、TOML、HTTP 头各有一套字母表

**现象：** 三个此前从未被审计过的出口，都能被普通用户输入触达。① 某篇文章的 frontmatter 写成 `title: "x\n[extra]\ninjected = true\n#"`，`moonpub export` 生成的 Zola 文件里标题值在第一个真实换行处提前闭合，`[extra]` 与 `injected = true` 成了真正的 TOML 字段，等于改写了下游站点配置。② AI 封面 HTML 用 `background-image:url('{png_name}')`，`png_name` 来自文章文件名，一个叫 `a';background:url(//evil)#.md` 的文件就能闭合 CSS 字符串注入声明。③ `moonpub init` 只转义 `"`，用户输入 Windows 路径 `C:\Users\me\articles` 会写出 `root = "C:\Users\me\articles"`，其中 `\U` 在 TOML 里是非法转义——它写出的配置自己读不回来。

**根因：** 前七轮修的是「用户文本进 HTML」，修多了就把「转义」当成一个动作、一套字母表。但安全性只相对于出口成立：HTML 正文要 `&<>`，HTML 属性还要管引号，URL 要协议白名单，TOML 基础字符串要 `\` `"` **外加** `\n` `\r` 和控制字符（真实换行会闭合字符串并另起一个键），CSS `url('...')` 要 `\'`，multipart 的 `filename="..."` 要挡引号与 CRLF（它是 HTTP 头，不是消息体）。这三处被漏掉，恰恰因为都不像 HTML——其中两处根本不是标记语言。还有一个更安静的问题：`escape_toml_string` 在 `export.rs` 和 `config.rs` 各有一份，函数体一模一样，漏的东西也一模一样。重复的转义逻辑不会随时间各自漂移，而是**一起漂移、一起保持错误**，所以审阅任一份都会看到一个「看起来合理」的函数。

**修法：** 统一到 `html::escape_toml_string`，覆盖 `\` `"` `\n` `\r` `\t` 与其它控制字符（按 `\uXXXX`），`export` / `config` / `init` 全部委派。`init` 里 footer 字段那三处手工 `.replace('\n', "\\n")` 必须同批删掉，否则真实换行会被二次转义成字面反斜杠加 n。`cover::escape_css_url_string` 负责 CSS 字符串口径（`\\`、`\'`、`\a` 与 `\d` 分别代表换行和回车，CSS 十六进制转义需要尾随空格来收尾，其余控制字符同样按十六进制）。`wechat::escape_multipart_filename` 由两条上传路径共用，且必须放在 `mime_for(filename)` **之后**，这样按扩展名猜 MIME 仍然看原始文件名。`config::unescape_toml_string` 补上 `\r` / `\t`，保证写得进也读得回。

**预防：** ① 每种字母表一个单测，断言载荷失去闭合容器的能力、普通值原样通过。② 一条端到端 `export` 测试：真的导出、截出生成的 frontmatter、断言没有任何一行以 `injected` 开头，且换行以字面 `\n` 留在标题值里——真正证明「文件仍是合法 TOML」的是解析回来，不是转义函数自己的输出。③ 断言写不变量、不写实现：「每个引号前都有反斜杠」，不是「输出里没有引号」。第一版用了后者，测试直接红了，因为转义并不删除引号、只是让它失效——这个红本身就是教训。

**文章角度：** 大家把「转义」当一个动词用，好像只有一件事。其实是四件事：正文、属性、URL、结构化值；再加两个容易忘的非 HTML 出口：CSS 字符串和 HTTP 头。判断标准不是「我调转义函数了吗」，而是「这个出口按哪套字母表解析，我说的是那一套吗」。

**证据：** `src/html.rs`（`escape_toml_string` 与两条单测）、`src/export.rs`（委派 + `export_cannot_inject_toml_fields_via_title`）、`src/config.rs`（委派，`unescape_toml_string` 接受 `\r`/`\t`）、`src/init.rs`（`toml_prompt_value` 委派；删掉三处手工换行替换；测试改名为覆盖引号/反斜杠/换行）、`src/cover.rs`（`escape_css_url_string` 与两条单测）、`src/wechat.rs`（`escape_multipart_filename` 与一条单测）、`src/push_browser.rs`（cookie 上传路径复用同一 helper）。956 → 962 tests，clippy 零警告，`fmt` 干净。

## 2026-11-22 CI 全绿，锁文件里却躺着一个已知漏洞

**现象：** 2026-11-22 晚上本地跑 `cargo audit`（advisory 库 1560 条），扫出 1 个漏洞 + 1 个 unsound 警告：`url 2.5.8` 命中 **RUSTSEC-2026-0592**（嵌套 `blob:` URL 调 `Url::origin()` 栈溢出，advisory 发布日期 2026-11-20，修复版本 ≥2.5.9）；`tokio 1.52.3` 命中 **RUSTSEC-2026-0386**（`AsyncFd::new` 等构造函数违反 I/O safety，unsound，2026-10-13）。而 `main` 上最后一次 push（2026-11-20T01:02）的 CI 是**全绿**的。

**根因：** 不是 CI 配错了，是**门禁只在代码变动时跑**。`build.yml` 的触发面只有 `pull_request` 与 `push: main`，`Security audit` 步骤只是其中一个 step。RustSec advisory 库是按天增长的，`RUSTSEC-2026-0592` 恰好在我们最后一次 push 之后才进库——那次 CI 扫的是一个当时的快照，结论"无漏洞"在当时为真，第二天就过期了。这类漏洞的触发条件不是"我们改了代码"，而是"世界变了"，用变更驱动的门禁天生抓不到。另有一层：两个 crate 都是**传递依赖**（`url` 由 `reqwest` / `chromiumoxide` / `ureq` / `tower-http` 拉入，`tokio` 既是直接依赖又被 `hyper` / `chromiumoxide` 共用），锁文件里不显眼，没人会主动去翻。

**修复：** `cargo update -p url -p tokio`，锁文件三处变更：`url 2.5.8 → 2.5.9`、`tokio 1.52.3 → 1.54.1`、`form_urlencoded 1.2.2 → 1.2.3`（`url` 的配套依赖）。cargo 按 `rust-version = "1.88"` 自动选了 MSRV 兼容的最高版本，不需要动 `Cargo.toml`——两条都是 semver 内的补丁/次要版本，没有 API 变更。复扫 `cargo audit` 退出码 0，零漏洞零警告。

**防复发：** 新增 `.github/workflows/audit.yml`：每周一 03:17 UTC 定时扫**已提交的** lockfile，另留 `workflow_dispatch` 手动触发。刻意不把它并进 `build.yml` 加 `schedule`——那会让 10 个 job 每周空跑一遍（构建、五平台打包、覆盖率），只为扫一个 advisory。单 job、只装 `cargo-audit`、缓存 `~/.cargo/bin` 与 `~/.cargo/advisory-db`，成本几秒。判据是"锁文件有没有踩到今天的 advisory"，与代码是否变动无关。

**证据：** `Cargo.lock`（三处版本变更）、`.github/workflows/audit.yml`、`docs/ENGINEERING_LESSONS_ZH.md` 本条。验证：`cargo audit` 复扫 `exit=0`；`cargo fmt --check` 干净；`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 零告警；`cargo nextest run --all-features` 976 passed；`./scripts/coverage.sh` 行覆盖 80.49%（与升级前一致，确认没有测试因依赖行为变化而失效）。

**文章角度：** "CI 全绿"是一个**带时间戳的断言**，不是一个状态。变更驱动的门禁衡量的是"我改的东西有没有问题"，衡量不了"我没改的东西有没有变坏"——依赖、上游 advisory、外部 API、证书有效期都属于后者。区分这两类，才知道哪些检查必须按时间跑，而不是按提交跑。

## 2026-11-22 `find_chrome` 覆盖率 0%，`cfg!(windows)` 让另一平台的分支永远红

**现象：** `./scripts/coverage.sh` 里 `system.rs` 是 **0.00%**（29 行全未覆盖），和它一起垫底的都是浏览器自动化模块。但 `find_chrome` 与浏览器无关——它只是在一张候选清单里找 Chrome 可执行文件，被 `cover` / `publish` 两条路都调用。

**根因：** 两个问题叠在一起。① 函数把候选清单写死在函数体内，并且直接读文件系统 / 跑 `which`，没有任何可注入的接缝，所以「按顺序取第一个命中」这条**纯逻辑契约**无法脱离运行环境测试——只能靠「本机恰好装了 Chrome」来间接执行，覆盖率天然是 0。② 更隐蔽的是 `if cfg!(windows) { "where" } else { "which" }`：`cfg!` 是**运行时宏**，两端分支在所有平台都会**编译**，于是 macOS 上永远执行不到的 `where` 调用变成一条永远红的假分支，Linux/macOS 的 `which` 分支在 Windows runner 上同理。这类"能编译、跑不到"的行会长期污染覆盖率分母，也会让 `rustc` 的 dead_code 分析看不出问题——因为它形式上是被使用的。

**修复：** ① 把候选清单提成 `const CHROME_CANDIDATES: [&str; 10]`，新增 `find_chrome_with(probe: impl Fn(&str) -> bool)` 承载顺序逻辑，`default_probe` 只负责「绝对路径查 `exists`、裸命令名查 PATH」，`find_chrome()` 变成 `find_chrome_with(default_probe)` 加 Windows 专属的 `LOCALAPPDATA` 兜底。② 平台分支改用 `#[cfg(windows)]` / `#[cfg(not(windows))]` 的**编译期**切分，非本平台的分支根本不进二进制。

**防复发：** `system::tests` 五条：全不命中返回 `None`；`Chromium` 只在第二条命中时返回它；全命中返回第一条（锁住「macOS app bundle 优先于 Linux 命令名」的顺序契约，改顺序会红）；候选清单无重复且三平台都有覆盖（锁住清单完整性）；`default_probe` 对 `/` 为真、对伪造绝对路径为假、对 `sh` 为真、对乱写名字为假。`find_chrome()` 本身只断言「找到时返回非空路径」，不断言一定找到——CI runner 上不该假设装了 Chrome。经验：**新增平台分支时先问「这行在另一个平台会不会编译」，会，就用 `#[cfg]`；只有确实是运行时才知道的分支，才用 `cfg!`。**

**证据：** `src/system.rs`（`CHROME_CANDIDATES` + `find_chrome_with` + 7 条单测）、覆盖率 0.00% → 64.04%（剩余未覆盖是 `const` 初始化行、`#[cfg(windows)]` 块与「本机有 Chrome 时走不到的 `None`」返回，属结构性不可达）、测试 976 → 983 passed、`clippy -D warnings` 零告警、总行覆盖 80.49% → 80.52%。

**文章角度：** 「这行代码有测试吗」和「这行代码会执行吗」是两个问题。跨平台项目里最容易骗过自己的写法，就是用一个运行时条件把两个平台的分支都编译进去——它让代码"看起来都被覆盖了"，实际每个平台各有一半永远不跑。平台差异应该是编译期的事，不是运行时的事。

## 2026-11-22 同一份代码，覆盖率测出 80.49% 和 79.79% 两个数

**现象：** 同一天、同一台机器、同一份源码，`./scripts/coverage.sh` 先后报出 `80.49%`（总行数 41791）和 `79.79%`（总行数 25616）。前者还被我写进了 PR 描述与 `docs/TEST_COVERAGE_ZH.md`，当成"今天的实测值"。

**根因：** `cargo-llvm-cov` 生成报告时会把 `target/` 下**所有** `.profraw` / `.profdata` 合并进来，而这些插桩产物按源文件路径索引。`src/cover.rs` 被拆成 `src/cover/{mod,styles,ai,capture}.rs` 之后，旧文件对应的插桩产物并没有消失，于是报告里同时出现一行 `cover.rs 3656 行`（文件实际 3068 行）和四行 `cover/*.rs`——**被删掉的代码仍在贡献分母，也被它自己的旧测试贡献分子**，两边一起漂移，最后得到一个谁都不是的百分比。拆分前那份 `80.49%` 里就掺着更早几轮重构留下的残影。清掉产物后，`main` 与拆分分支的差别只有 **0.01 个百分点**（79.79% vs 79.80%，多出的 50 行来自新模块的 `use` 与模块声明），这才是"纯移动"该有的样子。

**修复：** `scripts/coverage.sh` 在跑测试前先执行 `cargo llvm-cov clean --workspace`，默认行为；需要快速看趋势时用新增的 `--keep-artifacts` 跳过。文档里的实测值从虚高的 `80.52%` 更正为 `79.79%`（macOS）/ `79.68%`（CI Ubuntu），门禁 78% 不变。

**防复发：** ① 覆盖率默认先清后测——代价是一次重编，换来的是"同一个问题永远得出同一个数字"。② 报告里出现「已经删掉的文件仍然占一行」就是脏产物的铁证，看一眼总行数是否随源文件增减而单调变化即可自查。③ 任何对外引用的覆盖率数字，必须来自一次干净测量，并注明是否清过产物。

**证据：** `scripts/coverage.sh`（clean 步骤与 `--keep-artifacts`）、`AGENTS.md`、`docs/TEST_COVERAGE_ZH.md`。对照实验：`git worktree` 里对 `main` 用同一套命令测得 `79.79%` / 25616 行，与分支的 `79.80%` / 25666 行仅差 50 行。

**文章角度：** 覆盖率是个比值，分子分母都由工具决定。度量工具自己带状态（缓存、产物、增量），不清状态就测，测出来的往往不是代码的质量，而是上一次构建的残影——而且它偏乐观，因为它只会多算、不会少算。凡是"要拿来说服人"的数字，都值得先问一句：这次测量，清过场吗？

## 2026-11-23 13 条测试断言"脚本里有没有这段代码"，却没有一条验证分支

**现象：** `publish_steps.rs` 有 13 条单测，全部长这样：`assert!(FUCHA_SCRIPT.contains(".js_claim_source_selected"))`。它守的是「JS 脚本别被人误删关键选择器」，属于有用的护栏；但它的覆盖率是 **13.58%**（589 行里 509 行没执行）。也就是说，这个文件里真正决定成败的那部分——拿到微信后台返回的 JSON 之后怎么判断、走哪条分支——**一行都没被测过**。

**根因：** 编排函数直接吃 `chromiumoxide::Page`。`step_zanshang` 里的分支条件是 `state["enabled"]`、`opened["clicked"].as_bool()`、`after["enabled"]`，这些值只能从真 Chrome 里拿，而真 Chrome 在 CI 里既没有登录态也没有微信后台。于是「弹窗没关时该不该继续」「校验拦截后重试几次」「点完没生效要不要报成功」这类判断，只能靠人肉跑一遍真账号来确认。线上踩过的坑全在这一层：picker 没关挡住保存按钮（整轮设置不落库）、盲点"确定"命中别的弹窗、点了保存但没看到提示却报成功。

**修复：** 抽出 `StepIo` trait，方法集合刻意只覆盖 `step_*` 真正需要的六种能力：`eval_text` / `eval_bool` / `eval_u64`（执行 JS 取结果）、`click_at`（坐标可信点击）、`close_dialog`、`sleep_ms`。`impl StepIo for Page` 就是线上实现，测试用一个 `FakeIo` 按脚本内容返回预设应答，并记录调用顺序、等待时长与点击坐标。每个 `step_*` 返回 `StepOutcome`（`AlreadyDone` / `Applied` / `Skipped` / `Unverified` + 稳定原因码），把「走到哪条分支」变成可断言的值，而不是从 `println!` 的日志里猜。**生产段 22 个 JS 脚本体逐字节未改**（改动后用哈希逐一核对）。

**效果：** `publish_steps.rs` 行覆盖 **13.58% → 87.18%**，未覆盖行 **509 → 135**；测试 983 → 1009。新增的 26 条测试全部针对分支，例如「开关点不上时不许白等 2 秒」「被微信校验拦下后要等 3 秒再重试，且最终仍能成功」「保存后没看到成功提示只能报 `Unverified`，不能报 `Applied`」。

**防复发：** ① 判断「这段逻辑测过没有」要看分支，不要看行数：`assert!(JS.contains(...))` 让行覆盖看起来不为零，实际零行为验证。② 需要真外部系统的编排层，先把「需要外部系统给什么」收敛成一个窄 trait——窄的定义是"每个方法都对应一处真实调用"，不是为了抽象而抽象。③ 用枚举而不是日志字符串表达结果，否则测试只能靠抓 stdout。

**证据：** `src/publish_steps.rs`（`StepIo` / `StepOutcome` / `FakeIo` 与 26 条分支测试）、`docs/TEST_COVERAGE_ZH.md`。

**文章角度：** "有测试"和"被验证"是两件事。前者可以靠 `assert!(常量.contains("..."))` 伪造出很漂亮的数字，后者要求你能替外部世界编造一个答案。判断标准很朴素：如果明天有人把 `if dialog_open { retry }` 改成 `if !dialog_open { retry }`，你的测试会红吗？不会红的那部分，就是没测。

## 2026-11-23 覆盖率报告的三个百分比，引用时被拼成了两个列的数

**现象：** 2026-11-22 我把 `79.79%` 当成"行覆盖"写进了 PR 描述、`AGENTS.md` 和 `docs/TEST_COVERAGE_ZH.md`，还据此推算"门禁 78% 留了 1.7 点余量"。实际上 `79.79%` 是**区域覆盖**（Regions），真正的行覆盖是 `82.02%`，余量是 4 点。更糟的是同一个表格里"总行数 25616"取自 **Lines** 列——行数来自一列、百分比来自另一列，拼出来一个哪列都不成立的数字。第二天复测时才发现：清产物后的两次测量，行数变了（25666），百分比却一模一样（79.79%），因为这个百分比根本不随行数走。

**根因：** `cargo llvm-cov report --summary-only` 一行里塞了三组百分比：

```
Filename   Regions  Missed  Cover  Functions  Missed  Executed   Lines  Missed  Cover  Branches ...
TOTAL        30076    6077  79.79%     2598      508    80.45%   25666    4615  82.02%    0 0  -
```

人眼从左往右读，第一个百分比就是 Regions 的，很容易当成"覆盖率"。而门禁（`--fail-under-lines 78`）卡的是 Lines 那一列。于是"门禁通过"和"文档里写的数字"其实是两列不同的东西，只是都能对上 78%。

**修复：** `docs/TEST_COVERAGE_ZH.md` 的最新复测表拆成三行（行 / 区域 / 函数），每行标明是哪一列、行数多少；`AGENTS.md` 与 `scripts/coverage.sh` 的注释都改成"行覆盖 83.8%"，并写明门禁卡 `Lines`；余量从"1.7 点"更正为"5.8 点"。

**防复发：** ① 引用覆盖率必须说清是哪一列，行数与百分比必须来自同一列。② 自查手段：`--fail-under-lines` 的阈值行为可以反证列序——把 floor 临时设成略高于某个百分比，看它红不红。③ 看到"行数明显变了、百分比一位没动"就要警觉：多半是取错了列，而不是代码没变。

**证据：** `docs/TEST_COVERAGE_ZH.md`、`AGENTS.md`、`scripts/coverage.sh`；同一份代码的两次清产物测量：行数 25666 → 26132（新增测试导致），行覆盖 82.02% → 83.77%，而 Regions 一直是 79.8% 上下。

**文章角度：** 一个仪表盘上有三个指针，你指着最左边那个说"这就是速度"。错误不在于读错数，而在于从来没确认过自己读的是哪个数——尤其当它恰好也大于 78%、恰好也能通过门禁时，就没人会去核对。凡是拿数字做结论的地方，都要先问：这个数字的定义是什么，谁在用它做判断。

## 2026-11-23 三份「取 appid 和 secret」的重复，和一条永远不会假的判断

**现象：** `ship.rs` 只有 390 行，行覆盖 **24.05%**，是一键发布（cover → thumb → render → push → export）的唯一编排入口。它不依赖 Chrome 的地方——凭据解析、封面扩展名判定、封面字节落盘、风格校验——一条测试都没有，而 `cover_extension` 那段还直接决定微信会不会以 `ret=200002` 拒绝封面。

**根因：** 三件事缝在同一个 200 行函数里。① 同一段「读 `WECHAT_APPID` / `WECHAT_SECRET` → `WechatClient::new` → `access_token` → `upload_image` → 回填 `cfg.wechat_thumb_media_id`」被抄了**三遍**（AI 封面分支、模板封面分支、文章自带封面分支），改一处漏两处就是「一条通道修好了、另一条还是坏的」。② cookie 分支里留着 `if is_cookie_auth_method(&cfg) && cover_url.starts_with("http")`——外层的 `else if !is_cookie_auth_method(&cfg)` 已经筛过一遍，这个条件是**恒真**的：它以「保护」的样子存在，实际一个字节都没守住，还额外贡献一条永远跑不到"假"那边的分支。③ `ship::is_cookie_auth_method` 是 `Config::cookie_auth_from_env()` 的第二份实现，而 ship 的三条测试断言的是 `cfg.is_cookie_auth(Some("cookie"))`——测的是 config 的行为，ship 自己那份从未被执行。**测试名字里带模块名，不等于测了这个模块。**

**修复：** 按「需要外部世界给什么」切：`wechat_credentials(cfg, env)` 把环境变量做成注入点（同 `find_chrome_with` 的做法），`upload_cover_thumb` 收敛重复的传图 + 回填，`ai_art_cover` / `html_cover` / `existing_cover_thumb` 三个分支各归各位，`write_cover_bytes` 单独负责「清旧扩展名 + 落盘」，`style_fallback_warning` 把 D19 事故的防回退检查变成**返回值**而非直接 `eprintln!`（才能断言文案）。删掉本地 `is_cookie_auth_method` 改用 `cfg.cookie_auth_from_env()`，删掉恒真判断。硬/软失败语义逐处对齐原文：`access_token` 拿不到仍然 `?` 硬失败，单张封面上传失败仍只记一行 `⚠` 软失败。

**防复发：** ① 同一段代码写第二遍就该提函数——重复的代价不是行数，是「修 bug 时你只记得改自己看到的那一份」。② 任何条件都要过一遍「它可能为假吗」：恒真 / 恒假的判断不是保护，是噪声，它让下一个人以为这里被守住了，也让覆盖率多一条永远红的分支。③ 判断某模块测过没有，看**它的断言指向谁**——把三条 `ship_auth_method_*` 删掉不损失任何验证，因为 `config::tests` 里本来就有 8 条断言覆盖同一处（env 覆盖配置、大小写、两端空白、空串回落）。

**证据：** `src/ship.rs`（7 个 helper + 20 条测试）；行覆盖 **24.05% → 57.09%**（494 行，未覆盖 212）；总行覆盖 **83.77% → 83.93%**（Regions 81.45%、Functions 82.36%）；测试 1009 → **1022**；`clippy -D warnings` 零告警，`./scripts/coverage.sh` 门禁通过。

**文章角度：** 覆盖率低的地方，常常不是"没人愿意写测试"，而是"这段代码把三件事缝在了一起"。缝的地方既难测也难读：你得同时拥有微信凭据、Chrome、和一个待发布的工作区才能走完一遍。把它剪开之后，测试不是被"补"上去的，而是自己长出来的——纯逻辑拿走注入点就能测，剩下的薄薄一层老老实实留给人工闸。这就是「重构」和「补测试」其实是同一件事的原因。

## 2026-11-23 `configure` 的步骤顺序写死在 if 里，只有真浏览器能走一遍

**现象：** `publish.rs` 行覆盖 12.68%（473 行未覆盖），是当时全仓最低。`auto_configure` 里有一段 40 行的 `if` 嵌套，决定「跑哪几步、什么顺序、哪些步骤无条件执行」——这段逻辑在网上跑几个月都没出过错，却一条测试都没有。

**根因：** 编排本身就是控制流的**形状**，而形状没法被断言。`if run_step(A) { … } if run_step(B) { … }` 里藏着三条只在注释里的约定：① 空步骤列表 = 全跑；② `baocun` / `fucha` 不是可选步骤，前面跳过多少步它们都得执行，否则改动留在 DOM 里不落库、命令却报成功；③ 合集步骤永远不跑（微信 UI 未复核）。更麻烦的是「拼错的步骤名被静默跳过、命令照样报成功」这个坑 2026-11 修过一次，但那次的修复落在 **CLI 校验层**（`is_valid_configure_step`），执行层没有任何测试守着"校验器放行的名字必须真的对应一个动作"。

**修复：** 把顺序搬进数据：`configure_plan(steps, template_name) -> Vec<ConfigureAction>`（`Yuanzhuang` / `Zanshang` / `CollectionSkipped` / `Liuyan` / `Chuangzuo` / `Moban(name)` / `MobanSkippedNoTemplate` / `Baocun` / `Fucha` / `Yulan`），`run_configure_plan` 只负责 `match` 分派与证据截图位置；`step_enabled(steps, name)` 单独承载"空 = 全跑"的语义。顺手把 `step-test` 里内联的 token 解析提成 `token_from_home_url`（`token=` 在 URL 中间 / 在结尾 / 不存在 / 空值四种都要能安全落到空串）。

**防复发：** ① 顺序也是契约。凡"先做 A 再做 B"的业务规则，用数据表达才可断言；写成嵌套 `if` 就只能靠人记。② 无条件执行的步骤要从条件里**剥出来**放在函数体里，不要靠"刚好所有分支都调了它"。③ 跨层共用常量（CLI 校验器 ↔ 执行器）必须有测试跨过去：`every_name_the_cli_accepts_actually_reaches_a_step` 遍历 6 个合法名字，断言每个都能在计划里产出「非固定步骤」的动作，只改一处的漂移当场红。④ 截图这类副作用要钉在执行序列的哪一步之后，否则「日志里的图对不上哪一步」会在排障时浪费一整天。

**证据：** `src/publish.rs`（`ConfigureAction` / `configure_plan` / `step_enabled` / `token_from_home_url` + 10 条测试）；行覆盖 **12.68% → 33.17%**（606 行，未覆盖 405）；总行覆盖 **83.92% → 84.03%（CI）**、**83.93% → 84.04%（本机）**；测试 1022 → **1033**。剩余缺口几乎全在 `step_test`（240 行人工 E2E 诊断，逐步骤 `wait_enter` + 截图 + `ask_ok`，结构性不可单测）与 `login` / `health` / `test_*`（要真 Chrome）。

**文章角度：** 想让一段代码可测，先问「它的知识长在哪个形状里」。长在 `if` 的嵌套形状里，就只能靠人在真环境里走一遍；搬进一个 `Vec<Action>`，断言就能写成 `assert_eq!(plan, [...])`，顺便把「保存是无条件的」这种口头约定变成会红的测试。重构和补测试常常是同一件事的两面——不是因为测试难写，而是因为形状没给测试留位置。

## 2026-11-23 三份「编号 → 主题」的列表，靠"碰巧还对得上"维持一致

**现象：** `moonpub init` 的向导要打印 31 个主题供选择，然后按编号解析用户输入。这两件事当时写在同一个函数里，但用了**两份独立的列表**：打印是 31 行 `println!("    [5] paper — 纸张读书风")`，解析是 31 个 `match` 分支（`"5" => "paper"`）。它们中间隔着 30 行输出，谁也没引用谁。彼时两份确实一一对应——但那是巧合，不是保证。插入一个新主题却只改一侧，编号立刻错位，而且**不会报错**：用户敲 5 拿到 `notebook` 而不是 `paper`，一个合法主题名就这样安静地写进配置。

同源的第三份列表是 `Theme::names()`，而且**顺序还不一样**：`geek-black` / `blueprint` / `ai-lab` 在注册表里排第 5–7 位，在菜单里排第 24–26 位。所以"照着 `names()` 的下标去取菜单"这条路也是错的，而且错得很隐蔽——前三项恰好重合。

**根因：** 一个映射需要被"读"和"写"两个方向使用，却各自拥有了自己的副本。这类重复和其它重复不同：服务端与客户端各写一份协议会因联调而暴露，`match` 与 `println!` 各写一份顺序只能靠人眼比对 31 行——而这两段代码紧挨着，看起来像同一个东西，反而没人会去想"它们可能对不上"。

**修复：** `const THEME_MENU: [(&str, &str); 31]`（主题名 + 中文说明），打印菜单遍历它，`theme_from_choice` 按 `n - 1` 索引它。加两条不变量测试：① 菜单里的名字集合必须**等于** `Theme::names()` 的集合（不管顺序）；② 每个菜单项都必须 `Theme::is_known_name()`，且说明文字非空。第一条让"新加主题忘了进菜单"和"删主题忘了出菜单"两个方向都会红。

**顺带：** 菜单里给暖橙 / 米黄底的 9 个主题标上「（偏黄，不推荐）」。保留编号而不是删掉，是因为老用户记得住数字，删任何一项都会让后面全部前移——**修一个错，别顺手造一个更大的**。

**第二阶段（同一文件，另一个病）：** `init.rs` 415 行、行覆盖 **26.46%**，而覆盖的那 26% 全是「非终端 → 直接写样例配置」这条旁路。真正的交互流程（21 个 `prompt()`、footer / AI / 博客三个可选分支、`secret` 写进 `.env`）一条测试都没有——因为 `prompt()` 直接 `io::stdin().lock().read_line()`，测试没法喂它。抽出 `WizardIo`（只有两个方法：`is_interactive()`、`read_line(prompt_text) -> Option<String>`），「空行回落默认值」这条**业务语义放在 free function `ask` 里**而不是 trait 的各个实现里，所以真 stdin 与测试替身自动一致。顺手把 EOF 从"`.ok()` 吞掉错误 → 空串 → 再被空串逻辑兜住"的两层巧合，改成显式返回 `None`。

**效果：** `init.rs` 行覆盖 **26.46% → 95.36%**；测试 1033 → 1047，新增 14 条（含完整交互流程三条：全默认、footer 全开 + 写 `.env`、AI provider 影响 model 默认值）。剩下 23 行未覆盖，逐一能说清理由：`StdinIo` 的真 stdin 读写 10 行（被接缝替掉了，这正是接缝该有的样子）、三处写盘失败的错误映射 9 行（要只读磁盘）、两处断言失败才走的 `panic!` 2 行。

**防复发：** ① 同一个映射只允许有一份表，打印与解析都从它派生。② trait 只收「外部世界给什么」，不收「业务怎么解释」——「空串等于默认值」是业务规则，放进 trait 就得写 N 遍，也没法保证一致。③ 复测时用真 TTY 走一遍（`expect` 脚本驱动），因为单测里的假 io 永远证明不了 `is_terminal()` 在真实终端上返回什么。④ 看完覆盖率要能对每个未覆盖行分段说出理由；说不出理由的那一段就是下一个接缝。

**证据：** `src/init.rs`（`WizardIo` / `StdinIo` / `ask` / `THEME_MENU` / `theme_from_choice` 与 19 条测试）、`docs/TEST_COVERAGE_ZH.md`。

**文章角度：** "碰巧一致"是技术债里最隐形的一种。它不需要维护，不产生任何告警，也不在 code review 里显形——因为它长得像两段各自正确的代码。它只在某次看似无关的改动后开始给出错误答案，而错误答案和正确答案一模一样（都是一个合法主题名），所以没人会怀疑。判断方法很朴素：同一份知识出现了第二次，就要问它是派生的还是复制的——派生的会跟着变，复制的只会碰巧对一次。

## 2026-11-23 九个发版 PR 的 CI 一个 job 都没跑过，而我把退出码读错了两次

**现象：** 回查十个已合并的发版 PR（v0.4.15–v0.4.24），前九个的 `build` run 全是 **`jobs=0`**、`conclusion=failure`，`gh pr checks <num>` 只输出一行 `no checks reported on the '...' branch`，全部被 `gh pr merge --squash` 直接合掉。第十个（v0.4.24）批准后 5 个 job 全绿，是唯一真正跑过 CI 的发版——`doc_version_contract`（校验 `ROADMAP.md` 版本等于 `Cargo.toml`）第一次被执行。它一直是绿的：不是当时没问题，是从来没人跑过。

**根因：** release-please 用 `GITHUB_TOKEN` 开 PR，GitHub 在人工批准前**不启动** run——run 记录存在，`jobs` 是空数组（有的记 `action_required`，PR 被合后记 `failure`）。而 `gh pr checks` 对空列表只给一行文本、退出码 **1**，没人去读那个 1。更关键的是**合并这条路不看 CI**：当时仓库没设 required checks，GitHub 的绿「Merge」按钮不校验，`gh pr merge` 也不校验。三道都空着，「一个 job 都没跑」和「全部通过」在操作上没有任何区别。

**后记（2026-12-12）：** 第三道闸补上了。`main` 现在要求 `test` / `coverage` / `msrv` / `secret-scan` / `windows-smoke` 五个 context 全绿，`enforce_admins=true`，禁强推、禁删除（配置与理由见 `docs/RELEASE_CHECKLIST.md` 的「分支保护」一节）。「绿按钮不代表 CI 通过」这个坑从机制上关掉了。但这个教训没有失效，反而多了一层：保护只认 **context 名**，不认「该不该跑」。某个必绿 job 因为改名、被 `if:` 跳过、或 workflow 被扣住而没上报时，PR 会卡在 blocked，而 blocked 的现象（按钮灰、`gh pr merge` 报 base branch policy）长得像「有冲突」，最容易引出的错误动作就是去松保护设置。所以 `scripts/release-pr-check.sh` 加了第 4 步：从 GitHub 读必绿清单（不硬编码），逐个核对是否真的上报过，缺了直接 exit 3 并点名——把「改设置」这条歪路在脚本里堵掉。

**我自己读错的两处（这才是可复用的部分）：**

1. 第一次在 `gh pr checks 238 2>&1 | tail -5; echo $?` 里读退出码——读到的是 `tail` 的 **0**，把工具返回的 1 抹平了，还据此把 "exit 0" 写进了 `docs/RELEASE_CHECKLIST.md` 和本文。
2. 想绕开 ①，改用 `gh run list --branch <head>` 找被扣住的 run，报出 13 个——每个发版 PR 的头分支名都是同一个 `release-please--branches--main--components--moonpub`，那是 v0.4.9–v0.4.23 的全部历史 run。正确的键是 **head commit SHA**。

两次都不是工具骗人，都是我在「命令有输出」的地方停止了核对。真正的证据在 run 本体（`jobs=0`），而我从没点开过。

**修复：** ① `scripts/release-pr-check.sh` 把三件事变成退出码：内置 `ALLOWED_FILES` 判定纯版本 PR（越界 exit 2）；按 **head SHA** 找被扣住的 run，`--approve` 时逐个 `POST /actions/runs/<id>/approve` 并等完成；按 `gh pr checks` 的 state 分档统计，**空列表也 exit 3**，绝不退化成通过。② 事后回改已经被写错的文档（`docs/RELEASE_CHECKLIST.md` 第 3 步、脚本首段注释、本条）——错的知识比没有知识危险，因为下一个人会把它当依据。

**防复发：** ① 读退出码要在**没有管道**的语句上读：`cmd | tail` 后面 `$?` 拿到的是 `tail` 的。既要留输出又要退出码，就 `out=$(cmd 2>&1); code=$?`。② "没有输出"与"通过"必须在代码里分开，聚合型工具（`gh pr checks`、`gh run list`）的空结果一律单列一档。③ 合并前该问的是「这个 run 有几个 job」，不是「有没有红」——`jobs=0` 是最直接的"没跑"信号，比任何 conclusion 都硬。④ 同名分支 ≠ 同一次 PR，能落到 commit 就别停在 branch。⑤ 门禁脚本要用假 `gh` 把负路径跑出来（四条退出码 `3 / 2 / 1 / 0`），否则只是"看起来在检查"。

**2026-11-30 补正（上一条的第 ④ 条只对了一半）：** 用 head SHA 当键是对的，但**不能交给服务端过滤**。`gh run list --commit <sha>` 走的 `?head_sha=` 参数，对 `pull_request` 事件的 run 比对的是 PR 的**合并提交**，而不是 run 自己的 `head_sha`。实测 #279：run `46356770692` 的 `head_sha` 就是 PR head `4aa3445`，`?head_sha=4aa3445` 却返回 `total_count: 0`。于是门禁脚本把「有 run、只是被扣住」误判成「CI 从未跑过」（exit 3 的诊断文案还写着"必要时重新 push 一次"——而 bot 用 `GITHUB_TOKEN` 推的提交根本不会触发 workflow，照做只会空转）。修法是拉最近一页 run，用 `jq` 在客户端按 `head_sha` 筛。教训：**过滤参数返回空结果时，要拿已知存在的那一条去反证过滤器本身**，否则你验证的是查询语句，不是被测对象。

**证据：** 九个 run（`44235951774` / `44448954683` / `44455667555` / `44471618468` / `44480091322` / `44491669185` / `44515499037` / `44527055412` / `44551374756`）全部 `jobs=0`；v0.4.24 的 `45099669061` 为 `jobs=5` success；`gh pr checks 239` 退出码 1 的实测；v0.4.23 的资产比 release 发布晚 9 小时 37 分（`published=2026-11-19T15:14:12Z`，资产 `2026-11-20T00:51:19Z`），v0.4.24 只差 1 秒——手工补资产和自动上传的区别就写在这两个时间差里。

**文章角度：** 让一条命令"看起来通过"很容易，只要不读它的退出码。让一条流水线"看起来严谨"也很容易，只要每一环都有输出。真正稀缺的不是命令，是有人问一句"它到底检查了几项"——`5 个全部通过` 和 `no checks reported` 之间的差别不在屏幕上，在有没有人点开那个 run 看过 `jobs` 这一栏。

## 2026-11-25 深色主题的总结块：白底配浅色字，一个字都看不见

**现象：** 用 `geek-black` 渲染一篇带 `:::summary` 的文章，视觉检查截图时发现结尾"总结"块里**正文几乎完全消失**——只有一行绿色的"总 结"标题还看得见，块内文字几乎与背景同色。换 `nord` 复现同样问题；浅色主题（`blueprint` / `porcelain` / `mist` / `mono`）全部正常。这不是截图问题，是渲染产物本身的问题：把 HTML 拿去 `preview` 或推到公众号，读者看到的就是一块"看不见的字"。

**根因：** `src/markdown/blocks.rs` 的 `render_summary` 把块背景硬编码成 `background:#fff`，而块内文字用 `theme.heading_color`——深色主题下这个值是近白色（`geek-black` 的 `#f8fafc`）。白底 + 近白字 = 对比度趋近于零。同文件的 `render_steps` 有同一个病：白底硬编码，正文用 `theme.text_color`（`geek-black` 的 `#cbd5e1`，浅灰）。其它所有块（`intro` / `callout` / `card` / `letter-card` / `scene-card` …）都统一用 `theme.block_bg` 做底色，深色主题下 `block_bg` 是深色（`#111827`），浅字配深底成立。**这两处是例外，而"例外"正是 bug 藏身的地方。**

**修复：** 两处的 `background:#fff` 都改成 `background:{}` 并传入 `theme.block_bg`，与其它块统一。深色主题（`block_bg` 深）得到深底浅字，浅色主题（`block_bg` 是极浅色）得到近白底深字，两个方向都成立。浅色主题的观感变化极小（`blueprint` 的总结块从纯白变成 `#eff6ff`，与引言块同色系，反而更协调）。

**防复发：** ① 块级容器的底色必须来自 `theme.block_bg`，禁止在任何块里硬编码 `#fff` 这类"看起来安全"的绝对色——它只在浅色主题下安全。② 加测试 `dark_themes_never_render_white_block_backgrounds`：遍历 `geek-black` / `nord` / `geek` / `dark` 四个深色主题，对 `summary` 与 `steps` 同时断言「产物里不含 `background:#fff;`」且「产物里含 `theme.block_bg`」。这条测试是双向的——改了底色会红，改回白底也会红。③ 主题式的"配色契约"应该按**深色主题遍历**来测，而不是只拿 `default` 测一遍：默认主题永远是最安全的那一个，用它测等于没测。

**证据：** `src/markdown/blocks.rs`（`render_summary` / `render_steps` 改 `theme.block_bg`；新增测试 `dark_themes_never_render_white_block_backgrounds`）；全量测试 1047 → **1048**；`cargo fmt --check` / `clippy -D warnings` 干净；视觉验证：`geek-black` 修复前总结块文字不可见、修复后深底浅字清晰可读，`blueprint` 修复后为极浅蓝底、文字正常。

**文章角度：** 一个颜色写在主题里叫"配色"，写死在模板里叫"假设"。`#fff` 这个假设在 20 多个浅色主题下都成立，所以它能活很久——直到第一个深色主题的用户把文章发出去，读者看到一块空白。判断方法是：任何"绝对色"出现时，问一句"它在深色主题下还成立吗"；如果答案取决于主题，那它就该来自主题。

## 2026-11-26 扫码登录只给 120 秒：窗口弹出来了，人还没到手机旁边

**现象：** 同一天两次 `moonpub login` 都以 `login timeout: QR code not scanned within 120s` 结束，而浏览器窗口确实弹出来了、二维码也确实显示着。第一次是我在等正在忙的用户，第二次是窗口开在后台、用户没看见。两次都不是网络或微信侧的问题：`push` 在此之前刚报过「cookie 会话已过期」，登录这一步是真的需要人来扫。

**根因：** `src/cdp.rs::wait_url` 把等待时长写死在函数体里（`Duration::from_secs(120)`），而它被三处「等人扫码」共用（`publish::login`、`cdp::setup_editor_for_draft`、`publish` 的 `step-test` 登录步）。超时后 `with_retained_resource` 会回收浏览器，已经载入的登录页跟着失效，下一次得重开窗口、重新加载页面、重新拿二维码——**失败的成本正好落在「差一点点就扫上」的那次尝试上**。同一个 120 还硬编码在报错字符串里，所以改时长而不改文案，提示就会开始撒谎。

**修复：** ① 拆出 `wait_url_with(page, needle, timeout_secs)`，`wait_url` 保留原签名转调，三个调用点无需改动。② 新增 `login_wait_secs()`：默认仍是 120 秒，`MOONPUB_LOGIN_TIMEOUT_SECS` 可覆盖；解析器 `login_wait_secs_from()` 对空串、非数字、`0` 一律回落默认值（`0` 若被当成「立刻超时」，表现是窗口一闪而过，比不设变量更难查）。③ 超时文案改为 `login_timeout_message(secs)`，把实际秒数和变量名一起打出来；`login` 的提示行也从「Waiting for…」改成「Waiting up to 900s for…」。

**防复发：** ① 等待循环里的时长必须是参数或可配置常量，不能写死在 `Instant::now() + Duration::from_secs(N)` 里——写死的那一刻就决定了「谁没有被照顾到」。② 报错文案里的数字必须和实际生效的值同源，`format!` 进来的秒数才是承诺。③ 交互式等待的默认值要同时照顾两种场景：自动化里没人扫码，短超时是对的；人手操作时窗口先弹出来、人再到手机旁边，两分钟经常不够。用一个环境变量把两者分开，比改默认值更安全（CI 不会因此多挂十三分钟）。④ 解析环境变量时「非法值回落默认」要连 `0` 一起判断，否则边界值会变成比不设更坏的行为。

**证据：** `src/cdp.rs`（`login_wait_secs` / `login_wait_secs_from` / `login_timeout_message` / `wait_url_with`）、`src/publish.rs`（`login` 用动态时长与文案）；新增 6 条测试（默认值、自定义值、首尾空白、五种非法值、文案带真实秒数与变量名、环境变量被读取后清理）；全量测试 1064 → **1070**，`cargo fmt --check` / `clippy -D warnings` 干净。实测 `MOONPUB_LOGIN_TIMEOUT_SECS=900 ./target/debug/moonpub login` 打印 `Waiting up to 900s`，扫码后 `[session: 15 cookies saved]`，紧接着 `push writing/articles/14-配图.md --render` 成功（`media_id 100019353`，2 张正文图上传 CDN，四项后台设置复核全绿，预览已送达）。

**文章角度：** 「提示语里的数字」是一种承诺。`within 120s` 写在错误信息里、`120` 写在等待循环里，看起来是同一件事，其实是两处独立的真相源——改了一处，另一处就开始骗人。这类问题的可怕之处不在 120 秒够不够，而在它只在**失败路径**上暴露：成功的时候没人读那句报错。

## 2026-11-27 导出的博客日期是 1970 年、摘要是标题、图片全是断链

**现象：** 为写「写一篇，两处发」那篇使用说明，拿 14 篇跑 `moonpub export`，输出是 `exported /tmp/mp-blog/content/1970-01-01-14-配图.md`。打开看四处都不对：`date = 1970-01-01T00:00:00Z`、`description` 与 `title` 一字不差、`categories = ["读书"]`（这篇文章讲配图，跟「读书」没有任何关系），正文图片还是 `../assets/2026-11-26-images/01-width-compare.png` 这种相对路径——对 Zola 是断链。命令本身**退出码 0、没有任何警告**，不打开导出结果根本发现不了。

**根因：** 三处都在 `src/export.rs`，是同一个形状：文章里已经有这个值，代码却另写一个顶上。

1. `front.date.as_deref().unwrap_or("1970-01-01")`——没写 `date:` 就回落 epoch。而**文件名是用 date 拼的**（`format!("{date}-{slug}.md")`），所以文件名也变成 `1970-01-01-xxx.md`；Zola 按 date 排文章，整站会一起掉到时间轴最前面。frontmatter 不写 date 是常态，14 篇就没写。
2. `build_zola_frontmatter(&title, &date, &tags)` 里 `escape_toml_string(title)` 传了两次，description 位置也是 title。文章明明有 `digest:`（作者专门为公众号写的摘要，14 篇写了 95 字），一个字没用上。
3. `categories = ["读书"]` 是写死在 `format!` 里的字面量。
4. `replace_wechat_images` 只处理 `mmbiz.qpic.cn` 这种 CDN 链接，本地相对路径原样输出。可是 `../assets/x.png` 相对的是**写作仓库**，抄进博客仓库的 `content/` 目录就是指向一个不存在的位置——moonpub 自己的标准写法（`../assets/…`）恰好是 Zola 的破图写法。

**修复：** ① date 按 `front.date` → 文件最后修改时间（`fs::metadata().modified()`）→ 最后才 epoch 的顺序回落；日期换算抽成新模块 `src/timefmt.rs`，`intake.rs` 与 `intake/photos.rs` 原来各有一份 `civil_from_days`（后者靠 `super::` 借用），现在只剩一份。② description 按 `digest:` → 正文第一段（跳过标题、引用块、图片、代码围栏）→ 最后才 title 回落；新增 `first_body_paragraph`，因为 14 篇开头就是一段 `> **项目**：MoonPub …` 的引用块，拿它当摘要会在搜索卡片里出现半句话。③ categories 只认 `[blog].category`，没配就不写这一行；categories 和 tags 都空时连 `[taxonomies]` 段一起省掉（Zola 允许缺省，留空段只是噪音）。`export_article` / `ExportContext` 增加 `category` 参数，`app.rs` 与 `ship.rs` 两个调用点都传 `cfg.blog_category`。④ 新增 `export_local_images`：把正文里的本地图片复制进 `[blog].root/static/images/`，引用改写成 `/images/<文件名>`；只认相对路径（`http(s)://`、`data:`、`/images/…` 原样保留）；同名不同内容加 `-1` `-2`，同名同内容复用。图片不存在时**报错而不是跳过**——破图属于「上线后才发现」的问题，导出是本地操作，当场报出来改一行 Markdown 就能修。

**防复发：** ① **回落值会被写进产物**——它决定排序、决定文件名，所以它不是「保守的兜底」，而是一个会被读者看见的决定。回落成 epoch 等于把所有文章钉在时间轴最前面；没给日期就用文件自身的时间，那是使用者能理解的第三选择。② `format!` 里出现业务字面量（分类名、栏目名）时问一句「这个值对每一篇文章都成立吗」，答案几乎总是否。③ 摘要类字段按「更具体 → 更泛」回落：作者写的 digest > 正文首段 > 标题；把标题同时当 title 和 description 是零信息量的兜底。④ 导出产物要**自包含**：博客仓库里不能引用写作仓库的路径。任何「原样抄过去」的字段都要问一句「这个路径/ID 在目标仓库里还成立吗」，相对路径、绝对路径、CDN 链接三种形状的答案都不一样，所以不能只处理其中两种。⑤ 日期换算只留一份实现，新增 6 条 `timefmt` 测试（epoch、闰日、平年同一天、epoch 之前、跨日边界、负秒必须向下取整）。⑥ 5 条 export 测试锁住前面三个缺陷：没 date 时文件名不含 `1970-01-01`、description 等于 digest、无 digest 时取正文首段而不是引用块、没配 category 时不写分类、配了要写对。

**证据：** `src/timefmt.rs`（新模块，6 条测试）、`src/export.rs`（`article_date` / `first_body_paragraph` / `build_zola_frontmatter` 改五参 + 5 条测试）、`src/plugin.rs`（`ExportContext.category`，测试改成断言该字段真的透传到 target）、`src/config.rs`（`blog_category` + 1 条测试，顺带验证 `[wechat]` 里的同名 key 不会被误读成分类）、`src/app.rs` / `src/ship.rs` 调用点、`src/intake.rs` / `src/intake/photos.rs` 改复用（删掉 intake 里重复的 `civil_from_days_formats_unix_epoch`，断言已由 timefmt 覆盖）。图片侧 6 条测试在 `src/export.rs`：本地图被搬进 static 并改写路径、外链与站内路径不动、同名不同内容不覆盖、重复导出复用、缺图报错点名文件、带空格的 `<…>` 路径；另有 1 条纯函数测试守 `rewrite_image_links` 不吃普通方括号、不吃未闭合语法。全量测试 1072 → **1090**，`cargo fmt --check` / `clippy -D warnings` 干净。实测：14 篇导出为 `2026-11-26-14-配图.md`、description 是 digest 原文、无 categories 行；另配 `category = "写作工具"` 导 15 篇，得到 `categories = ["写作工具"]`。

**文章角度：** 这三个缺陷是同一个形状——**文章里已经有这个值，代码却另写一个**。文件有 mtime、文章有 digest、分类本该来自配置，三处都被一个「看着挺合理」的默认值顶掉。默认值最危险的地方不是它错，而是**它永远不报错**：文件正常生成、退出码 0、没有警告，只有打开博客看到所有文章都停在 1970 年，才知道发生过什么。判断方法是：写回落逻辑前先问「这个值使用者还能从哪儿得到」，先从文章和文件里找；真要给默认值，就挑一个**一眼能看出不对**的，别挑看起来正常的。

## 2026-11-28 preflight 说图片齐全，push 时微信一张 SVG 都不收

**现象：** 文章里放一张 Mermaid 导出的 `chart.svg`（或任何矢量流程图、图标），`moonpub preflight` 的 `image_links` 报 pass、「all N local image reference(s) resolve on disk」，`moonpub push` 却失败。错误来自 `/cgi-bin/media/uploadimg`，说的是「仅支持 jpg/png」或干脆一个和图片内容无关的 API 错误；同一篇里若还有一张 2 MB 的手机照片，也会以同样方式失败。两条上传通道（API 与 cookie）各有一套格式判断，报错还不一样。

**根因：** `preflight` 只检查「引用的文件在磁盘上存不存在」，`IMAGE_EXTS` 甚至把 `svg` 列为合法扩展名；而微信的正文图上传接口只收 **jpg/png、单张 ≤ 1 MB**。`mime_for()` 对不认识的后缀一律回落 `image/jpeg`（于是 `.svg` 被当作 jpeg 发出去），`upload_image_url()` / `upload_image_cookie()` 则只按后缀白名单放行 jpg/png、cookie 通道还单独卡 1 MB。这三处判断各自为政，没有任何一处把「这张图微信到底收不收」当作发布前的检查项，所以 preflight 的绿灯和 push 的失败可以同时成立。

**修复：** 新增 `src/image_prep.rs`，在两条上传链路（`push::upload_local_images`、`push_browser::upload_local_images_cookie`）真正发图之前统一预处理：① SVG/SVGZ 用 `resvg` + 系统字体光栅化成 PNG，2x 渲染（图表文字在手机上才看得清），单边上限 4096 px 防止超大 `viewBox` 吃爆内存；② gif/webp 取首帧重编码为 PNG（微信不支持动图/WebP 正文图）；③ 超过 1 MB 的图按 `(边长, 质量)` 阶梯逐级降采样，先试 JPEG 再试 PNG，直到 ≤ 1 MB；④ 数据与后缀不一致（PNG 数据叫 `.jpg`）也强制按真实格式重写，因为微信信的是文件名与 `Content-Type`。源文件一律不改，转换结果写到临时文件，`PreparedImage` drop 时自动删除。同时修 `preflight` 的假阳性：新增 `image_upload_ready` 检查，把「这几张会在 push 时被转换」提前说清楚；摘要检查也改用 `wechat::digest_units()`（UTF-16 单位）而不是 `chars().count()`，并把超限从 `fail` 降为 `warn`——因为 `push` 现在会用 `wechat::bound_digest()` 自动截断到 120 单位并加省略号。

**防复发：** ① **检查项必须和真实边界用同一个判据。** preflight 判「文件存在」，上传判「格式+大小」，两者不是一回事；任何「本地校验通过、远端才失败」的组合，都要把远端约束前移成一条检查。② 后缀不是格式：`mime_for()` 的 `_ => image/jpeg` 回落把未知格式伪装成合法输入，这类「兜底成看起来正常的值」正是最危险的默认值。③ 微信摘要按 UTF-16 计数，emoji 算 2，`chars().count()` 会少算，所以「120 字」的口径必须统一到一个函数。④ 新增 6 条 `image_prep` 测试（SVG 转 PNG 且不改源文件、小 PNG 不动、PNG 叫 .jpg 要重写、gif 转 PNG、坏 SVG 报真实路径、超大噪点图压到 1 MB 内）+ 3 条 `wechat` 测试（短摘要原样但折成单行、超长按 UTF-16 截断加省略号、emoji 算 2 单位）。

**证据：** `src/image_prep.rs`（新模块，6 条测试）、`src/wechat.rs`（`DIGEST_MAX_UNITS` / `digest_units` / `bound_digest` + 3 条测试）、`src/push.rs` / `src/push_browser.rs`（两条上传链路接入 `prepare_image`，摘要改走 `bound_digest`）、`src/preflight.rs`（`image_upload_ready` 检查 + 摘要改 UTF-16 口径）、`src/error.rs` / `src/protocol/error.rs`（新增 `ImagePrep` / `image_prep_failed`，`ErrorCode::ALL` 28 → 29）。新依赖 `image` / `resvg` / `tempfile`。设计参考 `tyrchen/wx-uploader` 的 `upload_images.rs`（SVG 光栅化、digest UTF-16 截断、封面 fit 留白）。

**文章角度：** 这个 bug 的教训不是「忘了支持 SVG」，而是**两套判据各自以为自己是对的**。preflight 检查「文件在不在」是诚实的设计，上传检查「格式对不对」也是诚实的设计，但没人负责回答「这两件事是不是同一件事」。写校验代码时最值得问的一句是：**我这个检查，和真正会失败的那一步，用的是同一个判据吗？** 如果不是，绿灯就只是「我查的那部分没问题」，不是「这件事能成」。

## 2026-11-29 `fs2::FileExt::unlock` 被 std 的 `File::unlock` 抢走，MSRV 直接破 1.88

**现象：** 给 `status.jsonl` 加文件锁后，`cargo build` 与全部测试都通过，但
`cargo clippy --all-targets --all-features --tests --benches -- -D warnings`
报 `incompatible_msrv`：`File::unlock` 从 1.89 才稳定，而项目 `rust-version = "1.88"`。
同一轮还报 `suspicious_open_options`：锁文件 `create(true)` 却没声明 truncate 行为。

**根因：** `use fs2::FileExt` 与 std 同名的 `File::unlock()` 在方法解析上撞车——
Rust 优先用 inherent method，于是 `guard.unlock()` 调的是 std 1.89 的新 API，
而不是我以为的 `fs2` trait 方法。`fs2` 的锁本来就在 `File` drop 时随 fd 关闭自动释放，
显式 unlock 既多余又埋了 MSRV 雷。`create(true)` 不写 `truncate` 则是另一个真问题：
锁文件必须常驻同一个 inode，语义上就是「不截断」。

**修复：** 删掉显式 `unlock()`，把持锁逻辑收进内部作用域，靠 guard drop 自动释放；
`.open()` 显式加 `.truncate(false)`，并把「锁文件常驻同一 inode」的原因写进注释。

**防复发：** ① 引入新 trait 时，若它的方法名和 std 的 inherent method 重合，
必须确认实际调用的是哪个——`cargo clippy -D warnings` 配 `clippy::incompatible_msrv`
是抓这类问题的正确工具，别只跑 `cargo build`。② 带 `create(true)` 的
`OpenOptions` 一律显式写 `truncate(true/false)` 或 `append(true)`，不靠默认。
③ MSRV 声明为 1.88 时，任何「看起来能编译」的新 API 都要用 clippy + CI 的
`cargo +1.88.0 check` 双重确认，本机工具链更新会掩盖问题。

**证据：** `src/status.rs` 的 `add_status`（内部作用域 + `truncate(false)`），
修复后 `cargo clippy ... -D warnings` 干净、1146 tests passed、行覆盖 85.17%。

### 巡检工具的第一版判据把 12 篇已发表文章全报成「待发」

**现象：** 新写的 `moonpub health` 首次在真实目录上跑，报告末尾列出「草稿箱待发 12 篇」——包括 `08`、`09`、`14`、`16`、`17` 这些早已在线上的文章。同时 19 篇文章无一 `clean`，`cover_safe_zone` 在 8 篇上报警。

**根因：** 两个判据都写宽了。①「有 `<slug>.media_id` 且 `status.jsonl` 里没有 `published`」被当成了待发——但作者一直是在微信后台手点发表，本地根本不会产生 `published` 记录，于是每篇推过的稿子都符合条件；进一步看，那 12 个 slug 在 `status.jsonl` 里连一条记录都没有，判据实际上退化成了「有 media_id 就算待发」。②`cover_safe_zone` 把方图 500×500 的裁切也算成问题，而 500×500 从 900 宽里切掉左右各 200px 是横版封面的固有几何，任何居中标题都会「损失」三成像素——这是设计预期，不是缺陷。

**修复：** ①待发判据收紧成「`status.jsonl` 里该 slug 的最新一条是 `ready`」，没有记录就不猜；报告的措辞也从「待发」改成「本地记录为『已推送、未发表』」，并提示「若其实已发表就跑 `mark-published` 补记」。②给 `ViewVerdict` 加 `is_severe()` / `is_square_only_clip()`，preflight 只在横版或缩略图切到内容时 warn，方图裁切降级为一句说明；19 篇里的 8 篇噪音降到 4 篇。

**防复发：** 三条测试钉住口径——`a_media_id_alone_does_not_make_a_draft_waiting`（只有 media_id 不算待发）、`a_draft_recorded_as_ready_and_never_published_is_waiting`（有 `ready` 才算）、`earlier_ready_status_does_not_override_a_later_published_one`（追加日志取最后一条）。`AGENTS.md` 的 `src/health.rs` 条目把「不能退化成有 media_id 就算待发」写成约束。

**证据：** `src/health.rs`（`run_health` 的待发分支、`report_text` 的问题分布行）、`src/cover/safe_zone.rs`（`ViewVerdict::is_severe`）、`src/preflight.rs`（`cover_safe_zone` 只收 severe）。修复前后同一个 `writing/articles` 目录：待发 12 篇 → 0 篇，`cover_safe_zone` 8 篇 → 4 篇。

## 2026-11-30 同一条上传约束写了三遍，改一处漏两处只是时间问题

**现象：** 修完「SVG 超容回退把 JPEG 字节命名成 `.png`」之后再读上传路径，发现同一组约束散在三处：
① 后缀白名单（`wechat::upload_image_url`、`push_browser::upload_image_cookie`、`push_browser::upload_image_material_cookie` 各写一串 `ends_with`）；
② `mime_for`（`wechat.rs` 与 `push_browser.rs` 逐字相同）；
③ multipart 请求体拼装（官方 API 用 `media` 字段、网页控制台用 `file` 字段，除了字段名和 boundary，分帧与 `Content-Type` 完全一样）。
1 MB 上限也在三处硬编码 `1024 * 1024`，而 `image_prep::MAX_IMAGE_BYTES` 早就定义了它。上一轮那个缺陷正是这类漂移的另一面：字节与后缀对不上时，只有一条路径会出错。

**根因：** 两套上传通道（官方 API / 网页控制台）是先后加的，各自图省事复制了一份；复制本身不产生 bug，产生 bug 的是「之后只改了一边」。当时没有任何测试直接断言另一条通道的分帧或白名单，所以漂移不可见。

**修复：** 把不变量收到唯一实现——`wechat::multipart_image_body(boundary, field, filename, data)` 负责 MIME、文件名转义与分帧；`wechat::is_uploadable_image_name` 负责大小写不敏感白名单；上限统一引用 `image_prep::MAX_IMAGE_BYTES`；`push_browser::read_image_for_upload` 供正文图与封面共用「白名单 + 上限 + 读文件」。删掉本地 `mime_for` 与两份校验拷贝（净 -63 行）。

**防复发：** `multipart_body_frames_field_mime_and_filename_escaping` 对 `media` 和 `file` **两个**字段名各断言一次——只测一个的话，把 `field` 参数写死成 `media` 仍然全绿，网页控制台那条路径就会悄悄发错字段名。`uploadable_names_accept_jpeg_spellings_only` 与 `local_upload_gate_mirrors_the_wechat_limits`（非 jpg/png、超 1 MB、合法文件三条，纯文件操作不需要 Chrome）钉住另外两处。受控变异两次：白名单恒真、字段名写死 `media`，对应测试都当场红，恢复即绿。

**证据：** `src/wechat.rs`（`multipart_image_body` / `is_uploadable_image_name` / 两条测试）、`src/push_browser.rs`（`read_image_for_upload` 及其测试）；1226 → 1229 passed，行覆盖 85.67% → 85.88%，fmt / 严格 Clippy 干净。

## 2026-12-01 开关形状判断写了四遍且口径不一，`mark-ready --bogus` 写出假 slug 还报成功

**现象：** `moonpub mark-ready --bogus` 返回 0，往 `.moonpub/status.jsonl` 写入
`{"slug":"--bogus","status":"ready"}`；`moonpub check --bogus a.md` 报
`unknown command: a.md`，错误反而指向那篇无辜的文章；`moonpub fetch --json`
返回 0 并打印 `unsupported URL: --json`，把参数错误伪装成正常的抓取失败；
`moonpub --articles -h status` 吞掉 `-h`，打印状态而不是帮助。

**根因：** 「token 以 `-` 开头就是开关，不能当路径或值」这条判断在 CLI 里写了四遍，
口径还不一致：`flag_value` 与 `path_and_flags_with_values` 的带值 flag 只拒 `--`
（放行 `-x`），`positional`/`path_arg` 完全不校验形状，`Options::parse` 的全局
`--articles`/`--config` 直接 `args.next()` 连 `flag_value` 都不走；`delete-draft`
和 `fetch` 又绕过 `positional` 自己 `rest.get(1)`。于是同一个 `-x` 在一条路径被拒、
在另一条变成状态日志里的 slug。这类漂移单靠覆盖率看不出来——每条路径都有测试，
但没有任何测试横跨它们比对口径。

**修复：** 抽 `looks_like_switch(&str)` 作唯一判据；`flag_value` 泛型化到同时接受
`&String` 与 `String` 迭代器，让全局扫描与子命令扫描共用同一个守卫；`positional`
拒绝开关形状并报 `UnknownOption`；`--articles`/`--config`、`delete-draft`/`fetch`
全部改走这两个助手。合法写法（`cmd <path> --json`、flag 前后置）保持不变。

**防复发：** 四条测试分别钉住八个零 flag 命令的前置开关、`delete-draft`/`fetch`
的前置 `--json`/`-x`、四个带值 flag 的单横线伪值、全局选项吞掉 `-h`/`--version`/
`--json` 的情形；每条都断言具体的错误变体，而不是只断言「报错了」。真实二进制
对 agent 报的八条命令逐条冒烟，确认 rc 与文案都改对、`status --json` 仍为 0。

**证据：** `src/cli.rs`（`looks_like_switch` / `flag_value` / `positional`、
全局变量扫描与 `delete-draft`/`fetch` 分支、4 条新测试）；1264 tests passed，
行覆盖 86.17%，fmt / 严格 Clippy 干净。

## 2026-12-01 摘要与封面各写了一套本地口径，磁盘产物和微信侧对不上

**现象：** `render` 写 `draft.json` 时用 `char_indices().nth(120)` 截断摘要，而
preflight 与 push 早已按微信的 UTF-16 单位计数（emoji 算 2）。100 个 emoji 是
100 字符但 200 单位，`draft.json` 照写不误，push 又原样发出去——preflight 那句
「push 会截到 120 并加省略号」是空头支票。同一轮的封面下载把扩展名从**整条 URL**
的最后一个点取：`/a.png?v=1.2` 得到 `.2`，PNG 字节被按 `image/jpeg` 上传；
`/cover?token=abc` 得到 `.com/cover`，临时路径的父亲不存在，写盘直接失败。

**根因：** `wechat::bound_digest`（UTF-16 口径）和 `cover::COVER_EXTENSIONS`（合法后缀
清单）都已是单一真源，但 render 里各抄了一份本地实现，`build_draft_json` 的注释甚至
还写着「preflight 用 chars().count() 校验」——真源改过之后，抄写那份没人跟。
这类漂移在中文摘要上完全隐身（1 字符 = 1 单位），只有 emoji 和带 query 的 URL 才暴露。

**修复：** `build_draft_json` 直接调 `wechat::bound_digest(digest)`，磁盘产物和 push
路径从此同一口径；新增 `cover_extension_from_url`，只看 path 部分的最后一段、按
`COVER_EXTENSIONS` 白名单放行，其余一律回落 `jpg`，query 与 fragment 不再参与命名。

**防复发：** 摘要测试断言的是 `digest_units(&got) <= 120` 且末尾有 `…`，不再断言
「120 个字符」——口径写在断言里，改回 `chars()` 会当场红。URL 测试同时覆盖
`?v=1.2`、`#fragment`、无扩展名和白名单外四种形态；只测「简单 URL」的话，
把 `split(['?', '#'])` 改回 `rsplit('.')` 依然全绿。

**证据：** `src/render.rs`（`bound_digest` 接入、`cover_extension_from_url`、2 条新测试、
2 条旧测试改按 UTF-16 口径断言）；1264 → **1266 passed**，行覆盖 86.17% → **86.18%**，
变异测试 7 个变异体全部抓住、0 存活。

## 2026-12-01 一个 date 同时是 TOML 值和文件名，两条下游都没设防

**现象：** frontmatter 写 `date: "2026-01-01\n[extra]\ninjected = true\n#"`，
`parse_yaml_scalar` 会把 `\n` 解成真实换行，导出的 Zola frontmatter 里就多出
`[extra]` 段和 `injected = true` 字段；写 `date: ../../../escaped` 则导出到
`content/../../../escaped-article.md`——博客目录外面。两种写法导出都报成功。

**根因：** `build_zola_frontmatter` 把 title / description / tags / category 都过了
`escape_toml_string`，唯独 date 裸插值进 `date = {date}T00:00:00Z`；文件名又直接
`format!("{date}-{slug}.md")` 再 `join`，而 `Path::join` 不会拦 `..`。date 是用户
可控字段，两个下游都默认它已经安全，入口却没有任何校验。已有的
`export_cannot_inject_toml_fields_via_title` 只守 title，反而造成「注入已修」的错觉。

**修复：** 在 `timefmt.rs` 加 `valid_date`（形状 + 真实日历 + 闰年校验），与
`date_utc` 同处一份日期真源；export 入口校验，非法直接报 `InvalidDate`（带文件
路径和原值），兜底路径的 `article_date` 由 `date_utc` 生成、天然合法。协议层复用
`ErrorCode::InvalidArticlePath`——对外错误码是给机器读的契约，不为内部字段新增。

**防复发：** `valid_date` 的形状测试点名换行、引号、`..`、`/`、全角数字；日历测试
点名 `2026-02-30`、`2023-02-29`、`1900-02-29`。端到端三条分别钉住路径穿越（断言
博客目录外没有文件）、TOML 注入（断言 content 目录根本没建立）、非法日历日期。
另有 `valid_date_agrees_with_its_own_formatter` 防「校验把自家兜底值判非法」——
正向格式化和反向校验必须同一套口径。

**证据：** `src/timefmt.rs`（`valid_date` 与 4 条测试）、`src/export.rs`（入口校验与
3 条端到端测试）、`src/error.rs` / `src/protocol/error.rs`（错误变体与分类）；
1266 → **1273 passed**，行覆盖 86.18% → **86.23%**，fmt / 严格 Clippy 干净。受控变异两次全部当场红：入口校验恒真 → 三条端到端测试全失败，且失败信息里真出现了换行与 `[extra]` 字段；日历校验改成 `day <= 31` → `2026-02-30` 被接受。全量 mutants 因新增错误变体把分类链一并卷入（55 个变异体 / 约 74 分钟），改用受控变异定点验证。

## 2026-12-01 读文件失败被当成「没内容可查」，preflight 在最该拦的时候亮绿灯

**现象：** 把 markdown 换成非法 UTF-8 字节（html / draft.json 都保留），preflight 报告
`markdown` / `html` / `draft_json` / `layout_audit` 全 pass，其余 warn / skip，
`passed=true`，`next_command` 请用户去 push——而 `title_limit` / `digest_limit` /
`image_links` 一项都没有。用户看到的是「markdown exists: yes」加上一张全绿的成绩单。

**根因：** `read_to_string(...).and_then(Result::ok)` 把读失败抹成 `None`，
`if let Some(md)` 那一整块检查随之跳过；而 `passed` 定义为「没有任何 fail」，
被跳过的检查不计入——「读不出来」因此等价于「检查通过」。文件存在性在前面单独
查过并通过，两种口径拼在一起才显得自相矛盾。

**修复：** 读失败时显式 push 一条 `markdown_unreadable` 的 fail（带文件路径和 io
错误），并在 `next_step_for_failure` 里给出「修成合法 UTF-8」的补救动作；
文件本来不存在时仍走原来的 None 分支，语义不变。

**防复发：** 测试用真实非法 UTF-8 字节构造正文，断言 `passed=false`、存在
`markdown_unreadable` 的 fail、`next_step` 含 `UTF-8`。受控变异把这条 fail 降成
warn，测试当场红——失败列表里仍能看到 `markdown_unreadable: warn`，但 `passed`
又变回 true，正是旧代码的行为。

**证据：** `src/preflight.rs`（读失败显式 fail、补救动作分支、1 条端到端测试）；
1273 → **1274 passed**，行覆盖 86.23% → **86.24%**，fmt / 严格 Clippy 干净；
变异测试 4 个变异体 3 抓住 / 1 无法变异 / 0 存活。

## 2026-12-09 `intake video` 写 Inbox 用裸 YAML 标量，标题带冒号就让 Obsidian 丢掉整段属性

**现象：** `moonpub intake video <url>` 把复用来的逐字稿写进 `Inbox/Video/*.md`，frontmatter
里 `source_title: <标题>` 是裸值。视频标题出现半角冒号时（`Rust: 所有权详解`、`AI: 从 0 到 1`
这类在中文技术视频里极常见），整份文档就不再是合法 YAML——用标准解析器读会直接报
`mapping values are not allowed in this context`，Obsidian 打开这篇笔记时属性区整块失效。
`source_url` 与 `original_file` 同理（vault 里的路径也可能带冒号）。

**根因：** `build_inbox` 用 `format!("{key}: {value}")` 手拼 frontmatter，而值来自
`vkh` 的 JSON（体量、内容都不受 moonpub 控制）。项目早有三份 `yaml_escape`
（`quote.rs` / `intake.rs` / `memoir.rs`），新模块没有复用，等于把已经踩过的坑重开一次。
更隐蔽的是 **moonpub 自己的读取器能忍**：`frontmatter_value` 用 `split_once(':')` 再
`trim_matches('"')`，所以 `check` / `--draft` / `find_existing_inbox_by_external_id` 全都
正常，只有真在 Obsidian 里打开才看得见——自测越顺，越容易漏。

**修复：** `intake::yaml_escape` 提升为 `pub(crate)` 并补上 `\r` / `\n` → 空格（值里带换行
等于在 frontmatter 里多写一行，标题 `a\nstatus: published` 会凭空注入第二个键）；
`build_inbox` 的所有字符串标量统一写成 `key: "<转义后的值>"`。标题在入口先折掉换行，
再做一次转义——它同时进 frontmatter 和正文一级标题，换行会把两边一起劈开。
引号不影响幂等匹配：`find_existing_inbox_by_external_id` 走 `frontmatter_value`，本来就会剥引号。

**防复发：** 两条测试钉住边界——`a_title_with_a_colon_stays_a_single_yaml_scalar` 断言该行
必须带引号；`a_newline_in_the_title_cannot_inject_a_key` 断言 frontmatter 里 `status:` 只出现
一次且换行折进同一个标量。另用独立解析器复核过（Ruby `psych`）：旧写法报
`Psych::SyntaxError ... line 3 column 19`，新写法解析出 `source_title => "Rust: 所有权详解"`。

**证据：** `src/intake_video.rs`（`build_inbox` 全部标量转义）+ `src/intake.rs`
（`yaml_escape` 提升可见性、补换行清洗）；1359 → **1361 passed**，行覆盖 86.00% →
**86.03%**（`coverage.sh` 口径：33834 行 / miss 4728；同次 `evidence.sh record` 记为 86.04%，
两次采样四舍五入差 0.01，未混用列），fmt / 严格 Clippy 干净。回归面确认：
`intake feishu` / `intake photos` 早已用同一 helper 的引号写法，行为不变。

## 2026-12-10 英文 help 注册表混进一整句中文，agent 读 `--json help` 会读半中半英

`src/help.rs` 是 CLI 帮助的唯一事实源，人看的页面和 `--json help`（`help/v1`，agent/Hermes 消费）都从它派生，约定全英文。并行会话加 `intake video` 时，`intake` 的一条 note 写成了整句中文：

```
"intake video <url> [--vault <dir>] [--draft] — 先问 vkh 这条来源处理过没有；处理过就复用逐字稿，不再转写"
```

其余 note 全是英文句子，唯独这条不是。moonpub 自己的测试不会发现——没有任何断言检查 notes 的语言，中英混排也能通过全部检查。只有逐行审帮助表才看得到。这类污染的直接受害者是机器消费者：`help/v1` 的 `commands[].notes[]` 会一半英文一半中文。

**根因**：唯一事实源缺少"语言一致性"这一不变量，靠人肉 review 兜底，而 review 又只盯代码逻辑、不盯文案语言。

**修法**：note 改为英文句子；顺手把同段 summary 的 `into Inbox` 补成 `into the Inbox`。加测试 `help_notes_are_english_sentences` 锁住 notes 不含汉字（CJK 统一表意文字区 `\u{4e00}..=\u{9fff}`）。

**关键：防回归测试一开始别把边界定太宽。** 第一版写成"整张注册表 `.is_ascii()`"，立刻被合法内容打脸——`quote`/`memoir` 的 usage 占位符 `<一句话> <出处> <文件夹>`、`configure` 的 summary 里 `原创 / 赞赏 / 留言 / 创作来源`（微信后台固定中文术语），这些都与 `docs/COMMANDS.md` 一致、是刻意设计。判据必须落到"整句说明性文字"这一层：只查 `notes[]`（英文句子数组）里的汉字，usage 占位符和专有名词放行。测试注释里写清为什么只查 notes，免得后人"順手"又扩回去。

**证据：** `src/help.rs` 两处文案 + 1 条测试；1361 → **1362 passed**，行覆盖 86.04% → **86.03%**（新增测试行摊薄，仍远高于 78% 下限），fmt / 严格 Clippy 干净，架构边界测试通过。改动纯文案 + 测试，不影响任何运行时行为。

## 2026-12-10 读了一篇宏观 AI 文章：先做「洞察 ↔ 已有机制」映射，再判有没有增量

**现象：** 用户给了一篇公众号文章（梁捷/看理想，2026-12-10，拆解四篇"AI 与一人公司"经济学论文），要求"看看我们的项目，吸收优化完善"。这类文章讲的是团队协作效率、市场集中度、企业规模经济，没有一行技术实现，也不是针对写作工具写的。

**风险：** 两种反应都是错的——把宏观理念硬翻译成 CLI 功能（编造需求），或者一句"跟我无关"直接丢掉（可能漏掉真实缺口）。正确做法是先把文章的每条洞察逐条对到项目已有机制上，看哪些已覆盖、哪些是真空。

**对照结果（五项全部已命中，无代码增量）：**

| 文章洞察 | moonpub 已有机制 | 判据出处 |
|---|---|---|
| 参差不齐的技术前沿：任务出界时盲从 AI 反而比不用更差（-19%） | 只做确定性本地生成；高风险平台抓取、自动历史抓取明确不做 | `ROADMAP.md` |
| 半人马模式：人当指挥官/审稿人，AI 干结构化苦活 | "the last click stays yours"，只生成本地文章+草稿，发表手动 | `README.md` |
| 流畅性造成的信任错位：漂亮表达被误当成无需复核的充分统计量 | 声明绑源码哈希；`memoir` 配文"宁可少说，也不能假装知道" | `scripts/evidence.sh`、本文「把照片做成文章」条 |
| 认知负荷被动转移：接手加工后钝化底层判断 | 逐字稿保留原话、ASR 误识读图核对不擅改；"检查了哪些东西要固定下来" | 视频知识库工作流、本文「检查通过的价值取决于检查了哪些东西」条 |
| 长尾生态位：大厂无暇的细分处才有一人公司的活路 | 本地优先写作副驾，明确不是云端代发 SaaS，免费核心不松动 | `ROADMAP.md` |

**判据（防复发）：** 以后收到"看这篇文章吸收一下"，先列这张映射表；全部命中就不动源码，如实说"已契合、无增量"。只有同时满足「文章要求的能力 moonpub 没有」+「对应真实用户路径」才算增量，宏观经济学对本地 CLI 不构成这种增量。用户反复要求实事求是、不硬凑功能，这条判据就是守那个边界。

**证据：** 文章 `https://mp.weixin.qq.com/s/8OzIAR32pEDG7omQWAjtrA`；对照后 `git status` 空、`HEAD=fff7a1e`（v0.4.41）——本轮零源码改动，发版状态与证据哈希不受影响。**可选文章角度：** "一个写作工具为什么故意不做自动发表"，可用半人马模式 + 参差前沿作理论支撑，但这是写作线选题，需用户定角度后才动笔。

## 2026-12-10 agent 能读到的命令模板，必须喂回解析器验证（不是只测字符串长相）

**现象：** `moonpub capabilities --json` 把 `command`（如 `["publish","{article}","--target","wechat-draft"]`）暴露给 agent，agent 照抄去调用。原有测试 `*_command_template` 只断言 JSON 里含这些字面量——字符串对，不代表命令还能解析。若某天 CLI 改名或 flag 规则变动，模板与解析器漂移，所有测试仍绿，但 agent 照模板发出的每条命令都失败。这次由 cuda-oxide 案例的「agent-friendly 组件暴露」观察项落地触发（视频里讲「每个暴露给 agent 的组件都要可验证」）。

**根因：** 机器可读契约的命令模板是「数据」，却只被当成「字符串」断言，没有做闭环——没把模板当作真实 argv 喂回入口验证。

**修复：** `src/plugin.rs` 新增 `advertised_capability_commands_are_parseable_and_match_their_kind`：遍历 `builtin_capabilities()`，把 `article_arg` 占位符换成 `demo.md`，整条喂给公开的 `Options::parse`，断言不报错、且解析出的 `Command::Publish`/`Command::Export` 的 target 与 capability 的 kind 一致。从真实数据源派生（不是手写清单），新增 target 自动纳入守卫；kind 用 match 全覆盖，新增未守卫的 kind 会编译期 panic 提示补 arm。注意 `parse_command` 是私有函数，跨模块只能用 `Options::parse`（`Command`、`Options.command` 都是 pub）。

**防复发：** 做了一次受控变异——把 zola 的模板命令改成 `export_broken`，守卫立刻红并报出具体 capability 与命令，证明不是恒真测试。**环境坑：** 变异后 `cp` 备份还原时 mtime 没更新，cargo 复用了变异版编译产物，导致「源码明明是对的、测试却报旧值」——`touch src/plugin.rs` 触发重编译后才恢复。以后做变异还原要么 `touch`，要么核对编译输出时间。

**证据：** 1362 → **1363 passed**（新增 1 测试），行覆盖 86.03%（持平）、门槛 78% 通过，fmt / 严格 Clippy 干净；evidence 重录 FRESH（source_hash `131b3c07…`）。零生产逻辑改动，只加测试 + 文档。

## 红线写在文档里，不等于守卫还在：从 assay 吸收不变量登记表

**现象：** 读 assay 的工程经验时看到一条真实失真——`AGENTS.md` 的不变量写着「证明 ⊆ 证据有门禁复核」，审计文档也照抄了这句，但实际没有任何断言在守它，靠的是「证明只在有 preview.json 时才填」这个生成顺序注释。对照 moonpub：`AGENTS.md` 里也有同类句式（`tests/module_boundaries.rs` 的「别把那条自检删掉——删了整组规则会变成恒真」），守卫目前齐全，但**靠人记哪条有守卫、哪条只是口号**，没有任何机器逐条对齐过。守卫被删、被改名、或从 check 链摘出去，code review 之外无人发现。

**根因：** 「写在 AGENTS.md 里」被当成了「有约束」。声明和约束之间的缝，只有被机器对齐才补得上；而「文档说有门禁」本身还会被当成证据抄进别的文档，失真被逐层放大。

**修复：** 新增 `invariants.toml` + `scripts/check-invariants.sh`（进 Justfile 的 `check` 依赖、CI `build.yml` 的 test job）。8 条红线逐条登记 `auto` 守卫（`文件::符号`）与 gate，机器核对三件事：守卫文件存在、符号整词匹配在文件里、gate 挂在 `just check` 依赖链（递归展开 Justfile recipe）。`manual` 条目必须写 `why`/`review` 且受 `max_manual` 上限——没有门禁可以是事实，但不能是默认。`--selftest` 用合成仓库跑 9 个破坏场景（守卫删除/改名/gate 摘链/id 断裂/title 空/未知字段/manual 超限/check 链空），全部按预期拒绝。

**防复发：** 三条边界务必守住。①**登记表只证明凭据存在，不证明凭据充分**——守卫被改成恒真空壳它抓不到，那靠守卫自带的可视自测（如 `http_policy::the_scanner_actually_reads_the_tree`）和变异测试；绝不能把「登记表通过」写进文档当「红线已证明」。②登记时**先核实符号真的存在**——本次写表时我凭印象编了 `truncation_never_splits_a_utf8_codepoint`，真实符号是 `digest_truncation_only_cuts_the_tail`，是检查脚本当场抓出来的；这正是 assay 说的「文档自述当证据」的翻版。③`unique` 类断言只在源码里判（`scripts/` 与文档不参与），否则改一句话就误报，误报会训练人忽略门禁。

**证据：** `./scripts/check-invariants.sh` 实仓 8 条全对齐（auto 7 / manual 1，上限 2）；`--selftest` 9 场景 9/9 按预期；真实受控变异（把 `http_policy` 守卫名改成 `renamed_away`）当场红并精确报出 `#1 守卫符号不在 tests/http_policy.rs 里`，还原后绿。零生产源码改动（只加脚本/登记表 + 接 Justfile 与 CI）。

## 从 assay 吸收门禁负向对账 + README 命令守卫（2026-12-10）

**现象：** 再读 assay（`refactor/raw-table` / `0fc6290`），除上一轮已吸收的证据门禁、不变量登记表外，还有两个机制 moonpub 没有：`gate-negative.sh`（`just check` 每道门禁必须登记「怎么证明它会红」，否则对账红）和 `check-readme-commands.sh`（README 里的命令真能跑）。判断该不该吸收时先做只读探针：把 README 40 条 `moonpub ...` 命令喂给 `Options::parse`，**全部可解析、失败 0 条**——所以这不是修真实 bug，两条都是预防性机制。

**根因：** 常规测试证明「正常产物能通过」，但没人故意弄坏门禁时，谁也不知道它拦不拦得住；同理，现有 `human_facing_command_lists_cover_every_command` 只保证「注册命令名出现在 README」，不保证「README 里带那些 flag 的命令真能解析」——加 flag、改参数规则、删选项后名字还在、测试全绿，用户照抄却失败。 assay 把这两条缝写成机器门禁，moonpub 的缝是真实的（当前没坏不等于不会坏）。

**修复：** ①`gates.toml` + `scripts/check-gates.sh`：7 道 `just check` 依赖逐条登记覆盖方式（`selftest`/`tool`/`runner`/`manual`），表与 Justfile 双向对账，声明 selftest 必须有 `--selftest` 标志，进 CI test job。②`tests/readme_commands.rs`：从真实 README（`include_str!`）抽命令、确定性替换占位符、喂给 `Options::parse`，断言全可解析；`checked >= 20` 防止抽取逻辑坏了导致恒真。零生产源码改动。

**防复发（可迁移判断）：**

1. **先探针再落地**：吸收外部项目的机制前，先用只读脚本量一下缺口是「真实 bug」还是「纯预防」。本轮 README 40 条全过 → 定性为预防，就如实说，不包装成「修 bug」；用户据此决定是否值得加机制。
2. **审计者不自指**：`check-gates.sh` 是 check 链的审计者，**不挂进 check 本身**——否则它得给自己登记「怎么证明会红」，无限递归。它单独跑 + 进 CI，「谁审计审计者」由它自己的 `--selftest` 回答。这是借鉴 gate-negative 时针对 moonpub 单包规模做的取舍（assay 的 gate-negative 也不在 check 链里）。
3. **变异验证是守卫的身份证**：两个机制都做了真实受控变异——改坏 `gates.toml` 的门禁名、把 README 的 `health` 改成 `healthh`，各自当场红并精确报出位置；没这一步，守卫可能只是恒真摆设。
4. **探针的失败先怀疑探针**：第一次探针报 2 条 README 命令失败，是剥离行尾注释只认「两个空格加井号」、漏了单空格；改成「任意空白加井号」即全过。别拿探针的误报当真实缺陷去改文档。

**证据：** `check-gates.sh --selftest` 8 场景（基线绿 + 7 破坏红）全通过；真实变异 `typos→typos_gone` 双向报出、还原后绿。`readme_commands` 变异 `health→healthh` 红并报 `README L301`、还原后绿。全量 1363→**1364 测试**全过、clippy/fmt 全绿、覆盖率 Lines 86.03%；evidence 重录 FRESH（新增的是 `tests/*.rs`，source_hash 只算 src 故未变，测试数已更新）。

## 再读 assay：不再搬机制，把当天真题的失真钉成守卫（2026-12-11）

**现象：** 用户要「吸收优化完善本项目 assay」。重读 `OmShiv/assay-research`（实为 `OmShiv/assay-research`，README/Makefile/gate.py/obligation.py/brief.py/hooks.py 全读）后发现，assay 的八项门检查里，moonpub 已经吸收了四项对单包 CLI 有价值的：证据绑定源码哈希 + 单调性（`evidence.sh`）、不变量登记表（`invariants.toml`）、门禁负向对账（`gates.toml`）、README 命令守卫（`readme_commands.rs`）。剩下的——HMAC 签名 append-only 账本、双人独立审查、blast-radius 风险分级义务、token 预算 brief——全是给「互不信任的多 agent 协作」设计的；assay 自己在 Threat model 里写「a floor, not a proof」，单人 CLI 搬进来只增维护面。所以这轮不是缺机制，而是当天真题暴露了一个已经吸收的教训没被钉死。

**根因：** 真机跑 `xhs-publish --probe` 时，`ensure_login` 用 `wait_url(page, "creator.xiaohongshu.com")` 判扫码成功——但登录页 URL `creator.xiaohongshu.com/login?...` 也含该域名串，脚本在登录页就误报「登录完成」、存了 7 条游客 cookie，随后发布页被 401 打回；probe 自己用正确判据 `!/login/i.test(href)` 才报未登录，两边打架。这正是 assay 反复警告的失真模式：**把「看起来像」当证据**（声明/直觉代替约束）。moonpub 缺的不是新门禁，而是这条当天新写的红线只有一句注释、没有守卫、没有登记。

**修复：** ①`src/xhs.rs` 抽纯函数 `xhs_logged_in(url)`（域名匹配 **且** 路径不含 `/login`，大小写不敏感，与 probe 的 JS 同源）+ `wait_logged_in()`（等 URL 脱离 login，与 `cdp::wait_url`「等含某串」相反）；`ensure_login` / `restore_session` 都走它，登录完成日志打印最终 URL 便于核对。②单测 `login_page_url_is_never_treated_as_logged_in` 锁死判据（三种登录页判否、三种登录后判是、外站/about:blank 判否）。③按 assay 的「红线必须绑定守卫 + 声明」模式，把守卫登记进 `invariants.toml`（id 9），并在 `AGENTS.md` 写明判据与禁用「含域名即登录」；这样守卫被删/改名/摘出 check 链会被 `check-invariants.sh` 当场抓住。

**防复发（可迁移判断）：**

1. **吸收外部机制前先做差集，不做全集**：把对方机制逐项对照"已有 / 真缺 / 不适用"，只对"真缺且适配本项目规模"的下手。assay 的多 agent 协议项对单人 CLI 是不适用，不是待办。
2. **「判状态」先看反例 URL**：任何 `url.contains(x)` 式的登录/完成判据，都要先问「失败态 URL 是否也含 x」。含站点域名、含 `creator`、含 `home` 都可能误判；正确判据是「正向标识 且 无失败标识」，并与诊断脚本用同一函数。
3. **守卫的身份证仍是受控变异**：把 `xhs_logged_in` 改回「含域名即登录」→ 单测当场红并精确报出登录页 URL，还原后绿。没有这一步，守卫可能只是恒真摆设（与上一轮 assay 吸收的判断一脉相承）。
4. **`cp` 还原源码要 `touch`**：受控变异用 `cp` 还原会保留旧 mtime，cargo 认为没变、吃变异版编译缓存，出现「源码已还原、测试还红」的假象。`touch <file>` 强制刷新 mtime 再跑。

**证据：** fmt/clippy `-D warnings` 干净、`cargo test --lib` **1319 passed / 0 failed / 1 ignored**；`check-invariants.sh` 9 条对齐、`--selftest` 9 场景全过；`check-gates.sh` 7 道一致；守卫受控变异双向验证。这次同时修好的 `xhs-publish --probe` 真机复跑：15 条 cookie、落到 `/publish/publish`、登录态已确认，上传/发布按钮命中，标题与正文选择器未命中（真机 DOM 缺口，另记）。

## 小红书真发：三类"假成功"误判与一条发布链路（2026-12-11 真机）

自动化真发小红书，连续踩了三类"把看起来像当成真的"误判，全部用 assay 式守卫（纯判据 + 单测 + 受控变异 + invariants 登记）钉死：

1. **登录判据**：`wait_url(..., "creator.xiaohongshu.com")` 把登录页 URL 也匹配了 → 没扫码就报"登录完成"。改为 `xhs_logged_in()` = 域名匹配且路径不含 `/login`。
2. **tab / 编辑态**：`/publish/publish` 默认是「上传视频」tab，没有标题/正文框 → 旧判断"选择器失效、等 F12"是错的。真相是先切「上传图文」tab、上传图片后才进编辑态，届时所有选择器命中。
3. **发布成功判据**：点一下发布按钮就 `published=true`，实际被弹窗拦住/点错按钮，URL 没变。改为 `classify_publish()` 必须拿到落地证据（URL 跳到 `/publish/success` 或成功文案）才确认，否则 `Unconfirmed`、踢回 login 为 `LoginExpired`。

**真发布按钮的坑（值得单独记）**：`<xhs-publish-btn>` 是空壳自定义元素——无 shadow DOM、`innerHTML=''`、textContent 空，两个按钮（暂存离开/发布）用 CSS + `submit-text`/`save-text` 属性画在宿主上，点击靠宿主内坐标分区。按文本/XPath 会误点左上角「发布笔记」入口 tab；按宿主正中心（50%）点在两按钮空隙、无效。解法：JS 读宿主 rect → 依次点右侧 60/70/80% 比例 → URL 一变即停（避免重复发布）。真机验证：URL 跳到 `/publish/success`、截图显示"发布成功"。

**「不支持连续空行输入」不是无害提示（原记录写「不影响链路」是错的，2026-12-11 更正）**：`human_type` 早期把 `\n` 一起塞进 CDP `insertText`，ProseMirror 把它当**字面换行**留在同一段里，再叠加自己的段落分隔，于是①弹提示、②**段落被挤成一行**——`note-01.diag.png`（19:28）里「…按拍摄先后排列。这一篇是前段：月亮、夜空与路边草木。」两段是连着的，肉眼可见排版已坏。修复（`4308d53`）：正文逐段 `insertText`（中文只有这条 trusted 路径），换行改用**真实回车键事件**（rawKeyDown → char(\r) → keyUp），`parse_note_md` 同时丢弃所有空行，正文里不存在 `\n\n`。**该修复到目前只有代码和单测，没有真机复验。**

**证据时序教训（这次真正该记住的）**：我曾拿 19:28 / 19:30 的两张真机截图宣称「修复后截图里没有提示」——而修复提交是 19:47。**截图早于修复提交，就只是旧行为的证据，永远不能当修复的证明。** 判据：引用任何截图前先比对 `git log -1 --format=%ad` 与截图 mtime，早于修复的一律标「修复前」。

**证据：** fmt/clippy 干净、`cargo test --lib` **1329 passed**；evidence 重录 **1393 / 84.25%**；`check-invariants.sh` 10 条对齐、`--selftest` 9 场景全过；`check-gates.sh` 7 道一致；判据守卫受控变异双向验证。真发单篇成功（18 图，《9月6日夜·回忆记录（1/2）》）。

**已验证 / 未验证的界线写在哪**：`docs/XHS_PUBLISH_ZH.md`。这份运行手册把「有截图为证」与「只是推测」分两节，并由 `xhs::tests::runbook_keeps_verified_and_unverified_apart` 锁住这两节不被合并——否则下一个会话会把猜测当事实引用，重复上面那次证据时序错误。截止 2026-12-11：只有 note-01（18 图）全程跑通；note-02 **无任何截图或日志**；真回车分段、段落空行、`#话题` 是否变可点、封面观感均未真机验证。

## 从 browser-use 借两条判据：动作前后都要有「看见的能力」（2026-12-11）

`browser-use/browser-use`（MIT，12.3 万★）是 Python + LLM 驱动的浏览器 agent，形态和 moonpub 完全不同（我们是确定性选择器 + Rust，不接大模型做决策）。因此**没有引入它的运行时，也不把它装成依赖**，只借了两条判据思路，落在 `src/xhs.rs`：

1. **点之前先做命中检测**（它的 `_point()` / `covered`）：每个候选点用 `document.elementFromPoint(x,y)` 查出真实落点元素，判断它是否属于目标控件。落点不属于目标 = 被遮挡，此时**报出遮挡者并拒点**，而不是点完靠 URL 变化猜。我们之前踩的「引导弹窗遮挡」正是这一类：弹窗盖在按钮上，点击全落在弹窗上，发布根本没发生。现在这条在点击前就被判出。
2. **动作之后比对页面前后状态**（它的 `_change()`：doc 身份 / URL / 节点数三项，输出 `navigated to X` / `page changed` / `no change`）：我们对应的是 `classify_publish()`，但更严格——不是「变了就算成功」，而是「必须有正向证据」。

**顺带发现的真 bug（比借鉴本身更值钱）**：写「按文案排除暂存按钮」时，重新审视了旧判据 `left_publish = 离开 /publish/publish 就算成功`。同一宿主里的「暂存离开」也会跳离发布页 → 旧判据会把「存成草稿」报成「已发布」。这是比「点了没反应」更坏的一类错：用户以为发出去了、实际没有，还可能因为「没看到」再发一遍，变成重复内容。已收紧为「成功文案 or 落在 `/success`」，draft / note-manage 两个反例进单测。

**可检验的结论：** 判据守卫做了**受控变异双向验证**——① 去掉文案过滤（按 `inside` 就近选点）→ `labeled_publish_button_wins_and_save_button_is_never_clicked` 变红；② 把 `inside` 恒置 true（忽略遮挡标志）→ `covered_publish_button_is_reported_not_blind_clicked` 变红。还原后 24 个 xhs 测试全绿。登记为 `invariants.toml` id=11/12。

**一条通用经验：** 「有新想法」和「发现旧判据是错的」经常同时发生。这次真正被修掉的那个 bug（草稿当发布），不是借鉴来的，而是**为了写新判据去重读旧判据**时看出来的。移植别人的机制时，顺手把同一条链上自己的旧判据重读一遍，收益往往大于移植本身。

## 把「我知道该怎么改」变成一条会红的检查（2026-12-11，读 Lauren Tan 的 AIE 演讲）

`poteto`（Lauren Tan，SpaceXAI Grokbot）那场《All Code Is Slop (Except Mine)》里有一句最可操作的：**「每次你纠正 agent，都尽量把它变成一条确定性检查，而不是往 AGENTS.md 再加一行 prose」**——因为她团队一个月合 1.1 万个 PR、revert 率 0.5%，靠的不是人盯人，而是把每条教训焊进门禁。她还给了两个具体现象，我们这边都对得上：

- **prose 层的规则不可执行**：注释、文档、AGENTS.md 是 agent 给自己「不按正路做」找理由的地方。规则必须下沉到代码、lint、测试。
- **UI 逻辑值得上属性测试**：他们用 Bombadil 对 UI 做属性测试，抓到了真实 UI bug。

于是这一轮把两条只写在文档里的规则改成了会红的检查，**两条都在当天抓到真漏洞**：

| 规则（原本只在 prose） | 变成的检查 | 抓到的漏洞 |
| --- | --- | --- |
| 正文不许有连续空行（之前靠「用真回车输入」保证） | `property_tests::xhs_body_never_has_consecutive_blank_lines`（随机行序列，1 万组） | 只由 `*` 组成的行（`**` 这类写空的加粗）通过「非空行」检查，`trim_matches('*')` 后变空串，`join` 造出 `\n\n` —— 正是编辑器弹「不支持连续空行输入」的那条 |
| 发布选点不许点「暂存离开」（之前靠单测举例） | `property_tests::xhs_click_plan_never_picks_save_or_covered_points`（随机命中网格，5 千组） | 兜底阶梯只卡了 `inside`，会选中**带文字**的「暂存离开」→ 点了就是存草稿。改成「落点必须完全无文字」才允许走阶梯 |

**这条经验的可迁移部分**：单测覆盖的是「我想得到的布局」，性质测试覆盖的是「任意布局」。浏览器里的坐标、遮挡、文案组合，恰好是我们想不全但机器能枚举的领域。`parse_note_md` 的漏洞也是同一类：我审过两遍那段代码都没看出来，随机行序列第一次就命中了。

**同时确认的边界**：演讲里「禁掉 99% 的注释」「禁 useEffect 这类需要 nuance 的 API」在我们这儿**不适用**——我们的注释是记录真机事实（为什么必须这么点），删了就丢掉唯一证据；Rust 也没有 useEffect 那种陷阱 API。**只借「把纠正变成检查」这一条**，不借它的具体禁令。

## 2026-12-12 gitleaks 对新格式 GitHub 令牌「能拦住，但认错了东西」

**背景**：GitHub 在 2026 年把 App 安装令牌（含 Actions 的 `GITHUB_TOKEN`）从 `ghs_` + 36 字符的短串改成 `ghs_APPID_JWT`，长度约 520 字符、含 `.` 与 `-`。官方 changelog 时间线：4-27 起分批推进，**10-02 全量完成**，为验证而提供的 `X-GitHub-Stateless-S2S-Token` 覆盖头 **11-30 起不再被尊重**。仓库收到的那条通知仍是「即将改用新格式，请用 override header 验证」——**照它做只会静默无效**，因为 header 已经过期。这类通知要先对官方 changelog 核时间线，再决定要不要动手。

**先排查本项目会不会坏**：查了三类会踩的形态——`len(token) == 40` / `${#TOKEN}` / `cut -c` / `token[:40]`：零处；正则 `ghs_[A-Za-z0-9]{36}`：零处；把 token 存进定长字段或按旧形状做日志脱敏：零处。token 只有两处用法，都是整体透传（`release-please.yml:27`、`build.yml:132`）。活证据：12-12 当天 `secret-scan` 8 秒通过、release-please run 成功，两次都发生在 token 已是 520 字符格式之后。**结论：不坏，而且已经在新格式下正常跑了两个多月。**

**但扫描侧确有一个真问题，只是和我最初的说法不一样。** 起初我引用第三方工具（`ghs-audit`）的复核结论，说「gitleaks 默认规则对新格式一个都没抓到」。用官方镜像实测后**推翻了这个说法**：

| 样本 | 默认规则 | 加上本仓库规则后 |
| --- | --- | --- |
| 旧格式 `ghs_` + 36 | `github-app-token`，匹配 40 字符 | 同上，另加 `github-app-token-stateless` 40 |
| 新格式（构造样本 651 字符） | **`jwt`，只匹配 639 字符**（前缀 `ghs_APPID.` 落在 match 之外） | `github-app-token-stateless`，**完整 651 字符**，另加 `jwt` 639 |
| 负样本（`ghs_short`、规则字面量） | 不命中 | 不命中 |

所以准确的说法是：**默认规则能拦住，但把它认成了「一个 JWT」**。告警里写「检测到 jwt 泄漏」，人第一反应是 session/cookie 那类东西，处置方向完全不对；正确动作是去吊销一个 GitHub App 安装令牌。这正是「被拦住」与「被正确识别」的区别——安全告警的可操作性取决于后者。

**做法**：仓库根加 `.gitleaks.toml`，`[extend] useDefault = true` 保留默认规则，再补一条 `github-app-token-stateless`（`ghs_[A-Za-z0-9._-]{36,}`，官方建议形状）。**不需要改 workflow**——读过 action 源码：它调 `gitleaks detect` 时不传 `--config`，而 gitleaks 会自己加载 source 根目录的 `.gitleaks.toml`（实测：把配置放进 source 根、不加 `--config`，新规则即生效）。

**复现（不装 gitleaks，用官方镜像）**：

```bash
docker run --rm -v <样本目录>:/src ghcr.io/gitleaks/gitleaks:latest \
  detect --source /src --no-git --report-format json --report-path /dev/stdout
```

先在只有样本、没有配置的目录跑一次（看到 `jwt` 639），再在放了 `.gitleaks.toml` 的目录跑一次（看到 `github-app-token-stateless` 651），两次对比就是证据。

**可迁移的部分**：第三方的「实测」不能直接当事实引用——它的版本、规则集、样本都和你的不同，我这台机器上的结论就和它相反。以及：一条安全规则的价值不只在「能不能发现」，还在「发现后告诉你的东西对不对」。

## 2026-12-12 「昨天成功今天崩」变的不是代码是路径：workspace 路径让 Chrome 回读 blob 失败并渲染进程崩溃

**现象：** 2026-12-12 用 `moonpub xhs-publish <合规包> --note note-01 --execute` 真发，图片挂上后约 1 秒页面渲染进程崩溃，命令只报一句「上传图片后未进入图文编辑态」；`note-01.diag.json` 是 4 字节的 `null`、截图没生成。更糟的是崩溃之后 `page.url()` / `evaluate()` / `find_element()` **永不返回**，整条流程挂死，只能 `pkill`；因为挂死，事件日志也没落盘，第一现场什么都没留下。用户视角就是「昨天还成功发布了，今天崩了」。

**根因：** 两个独立原因叠在一起，第二个把第一个的现场吃掉了。

1. **崩溃本身是路径，不是代码退步。** CDP `DOM.setFileInputFiles` 传的是 workspace 里的原路径（`~/Code/Rust/moonpub/writing/...`）。图片**确实挂上了**（`files=1`），页面随后建 `blob:` URL，渲染进程回读该文件时拿不到 → `log.entryAdded Failed to load resource: net::ERR_BLOB_REFERENCED_FILE_UNAVAILABLE`（url = `blob:https://creator.xiaohongshu.com/6ffdb937-…`）→ `Inspector.targetCrashed`（上传后 1019ms）。对照实验钉死：同一张图放 workspace 崩，复制到 `~/Downloads` 正常、复制到 `/tmp` 正常。
2. **挂死是没有超时。** 崩溃后 CDP 调用不返回也不报错，没有 timeout 就是永远等——所以 `dump` 没跑到、`diag.json` 是 `null`、事件日志没写。

**为什么昨天行：** 昨天发的是 Obsidian 归档里的另一个合规包（note-01 18 张 / note-02 5 张），路径不在 workspace 内，Chrome 恰好能读到。今天换成 workspace 内的包，路径变了。两件事不矛盾：**变的是输入路径，不是实现退步**。同时也要说清另一面——昨天那次跑的是旧实现，那次成功本来就不能证明当前实现；「昨天成功」和「今天崩溃」是两个问题，不该合成一个。

**修复：** 提交 `af00640`（只改 `src/xhs.rs`，464 插入 / 53 删除）：

- `UploadStaging`：上传前把本篇图片复制到系统临时目录（`moonpub-xhs-upload-<pid>-<nanos>/NN-<原名>`），把**副本**路径喂给 CDP。暂存区必须**活到整篇发布结束**（`Drop` 才删）——页面会持续通过 blob URL 回读，上传完就删会在后面某一步重新变成「文件不可用」。复制失败直接报错，**不静默回退原路径**（那等于回到崩溃态）。
- `CDP_CALL_TIMEOUT_MS = 5_000` + `cdp_with_timeout()`：所有 CDP 调用套超时，失联不再挂死。
- `spawn_event_log()`：上传**之前**就订阅 `EventTargetCrashed` / `EventFrameNavigated` / `EventFrameDetached` / `EventExceptionThrown` / `EventEntryAdded`（先 `Log.enable`）；`wait_editor_ready()` 每 500ms 采样 `{t_ms,url,js_alive,editor_hit}`，**失联或超时时先 `write_watch()` 落盘再 dump**。
- `MOONPUB_XHS_STOP_AFTER_UPLOAD=1`：进到图文编辑态就停，不填不发——做路径对照实验时不必担心把笔记发出去。

**防复发：** 6 个新单测：`upload_staging_copies_bytes_and_lives_until_drop`、`upload_staging_reports_missing_source_instead_of_falling_back`、`cdp_with_timeout_returns_none_when_the_call_never_returns`、`event_line_truncates_long_detail_but_keeps_label_and_stamp`、`file_inputs_js_is_read_only_and_reports_accept_and_files`、`stop_after_upload_switch_only_fires_on_an_explicit_truthy_value`。

两条**没做到位**、下次必须提前处理的：

- **失败现场会被下一轮覆盖。** `note-*.watch.json` / `immediate.json` 是固定文件名，成功那轮把崩溃那轮重写掉了（现在盘上是 `lost_at_ms: null`、`cdp_events: []`），崩溃时的 `cdp_events` 原文只剩会话记录。要复核失败现场，必须当场另存副本或把 JSON 抄进记录；靠「回头再来看」是拿不到的。
- **证据 FRESH 期间不要动 `src/xhs*.rs`。** `xhs-evidence check` 比的是每篇截图 mtime 与最后一次改动 `src/xhs*.rs` 的提交，任何改动都会立刻把它变 STALE，而刷新只能靠再真发一次（不可逆的外部副作用）。所以「再顺手改一行」这件事本身有成本。

**证据：** 崩溃现场（会话记录原文）：`log.entryAdded Failed to load resource: net::ERR_BLOB_REFERENCED_FILE_UNAVAILABLE` + `targetCrashed`，上传后 1019ms；`note-01.diag.json` = `null`。成功现场：`note-01.immediate.json`（`accept=".jpg,.jpeg,.png,.webp"`、`marked=true`、`file_count=1`、`file_names=["00-01.jpg"]`——已是暂存副本名）、`note-01.watch.json`（`editor_hit=true` @655ms、`lost_at_ms=null`）、`note-01.uploaded.png`（进编辑态）、`note-01.png`（20:55:43「发布成功」）。判据：`./scripts/xhs-evidence.sh check --package writing/photos-2026-select/20250807/xhs` → **FRESH**（截图 20:55:43 ≥ 代码改动 20:54:52 `af00640`）；`published` → `PUBLISHED: note-01`；再跑一次被台账拦下且未打开发布页。证据目录 `writing/photos-2026-select/` 未提交（178M 照片 + `index.md` 的 alt 含 GPS 坐标），只能在本地复核。

**文章角度：** 「昨天成功今天崩」最容易被归因为代码退步，实际变的可能只是输入路径——所以对照实验（同一张图换三个目录）比读 diff 更快定位。另一层：「崩溃后不返回也不报错」这种失败形态，没有超时就会把唯一的现场证据一起吃掉——诊断能力也是可靠性的一部分，不是可选的日志级别。

## 2026-12-12 文档声称了一个不存在的守卫：名字像的那个测试守的是另一件事

**现象：** `docs/XHS_PUBLISH_ZH.md` 的维护约定写着「『已验证』每一行都必须能指到证据，**这条由 `runbook_rows_point_at_evidence` 测试守着**」。查证：仓库里没有这个名字的测试。更容易踩的是下一步——`src/xhs.rs` 里确实有个名字很像的 `verified_rows_point_at_evidence_and_state_freshness`，很容易看了就以为「哦有守卫」。但它守的是另一组东西：每张表列数一致、提到截图的行必须写 `publish-log/`、§1 必须点名 `scripts/xhs-evidence.sh` 并给出 STALE/FRESH 结论。**它不检查证据单元格有没有内容** —— 空着只要列数对就过。名字像 + 确实存在 = 最容易误判的组合。

**根因：** 文档里的「由 X 守着」是**声明**，不是约束；声明和约束之间的缝只有被机器逐条对齐过才补得上（`invariants.toml` 文件头自己就写着这句话）。而那两个守卫都没进登记表：既存的那个从未登记，不存在的那个只活在文档里。结果是：一条纪律看起来被守住了，实际没有，于是可以放心地把没验证过的东西搬进「已验证」。

**修复：** 新增 `tests/xhs_runbook_contract.rs::runbook_rows_point_at_evidence`：扫 §1 里表头含「证据」的表格，逐行要求有截图 / 日志 / 源码路径 / `模块::符号` 引用或明写「无截图」；反引号里只有状态值（如 `cdp_events=[]`）不算证据，必须写产生它的那份产物。登记为 `invariants.toml` id=16；同时把一直存在却未登记的 `src/xhs.rs::verified_rows_point_at_evidence_and_state_freshness` 补登为 id=17。手册 §7 改成如实写明两个守卫各自管什么、不管什么。

**防复发：** 守卫自带两个自检：`the_evidence_scan_rejects_rows_that_point_at_nothing`（证明它会红，不是恒真空壳）和 `only_tables_with_an_evidence_column_are_checked`（证明表头识别没退化）；扫不到行直接报错（`rows.len() >= 10`），因为「扫不到行」等于「没有违规」。新建当天它就当场抓出两行：证据单元格里只有 `cdp_events=[]`、以及一行完全没写证据引用。

**证据：** 1537 tests passed / 1 skipped；`./scripts/check-invariants.sh` → 17 条（auto 16 / manual 1，上限 2）；fmt / 严格 Clippy / `taplo fmt --check` / `lint-docs` 全清。

**可迁移的部分：** 声称有门禁比没有门禁更糟——没有门禁时人会去查，声称有门禁时人就不查了。而「名字很像的另一个测试」比「完全没有」更危险：它足以让人停止追问。核对守卫时要比对**它断言的是什么**，不是它的名字。

## 2026-12-13 封面扩展名清单只认 png：静默失败被报成 40007 invalid media_id

**现象：** 一篇照片文章用 `<slug>.cover.jpg` 作封面、frontmatter 不写 `cover:` 时，`moonpub update-draft` 报 `errcode=40007 invalid media_id`。报错指向 media_id，但 media_id 是对的（`moonpub list-drafts` 拿到的长串）。同一篇文章只要在 frontmatter 里显式写上 `cover: index.cover.jpg` 就成功。

**根因：** 两条路径的封面扩展名清单不一致。`src/cover/mod.rs` 的 `cover_image_path` 按 `COVER_EXTENSIONS = ["png","jpg","jpeg"]` 找第一张存在的封面，而 `src/render.rs::resolve_cover_thumb` 的「frontmatter 无 cover」回退分支写死 `{slug}.cover.png`。`.cover.jpg` 于是走到 `if !generated.exists() { return Ok(None) }` —— **静默返回 None**，draft.json 完全不带 `thumb_media_id`，微信直接 40007。`src/preflight.rs::find_orphan_images` 是同源缺陷：只跳过 `{slug}.cover.png`，`.cover.jpg` 会被报成孤儿图。`ship` 下载远程封面时按 Content-Type / 魔数落盘，本来就会写出 `.cover.jpg`，所以这条路径不是边角。

**修复：** 两处都改成引用同一份 `crate::cover::COVER_EXTENSIONS`：回退分支按偏好顺序取第一张存在的文件，`preflight` 用 `.any()` 匹配文件名。清单仍只有一份，新增格式不会只在一条路径上生效（`COVER_EXTENSIONS` 的注释本来就写着「清单只此一份，两个消费者都引用它」，这次是把两个漏掉的消费者补上）。

**防复发：** 三条新测试钉住：`render::tests::resolve_cover_thumb_falls_back_to_a_generated_cover_jpg`（jpg 必须能解析）、`resolve_cover_thumb_prefers_png_when_both_extensions_exist`（按清单顺序而不是创建顺序：jpg 先落盘也要取 png）、`preflight::tests::jpg_cover_is_not_an_orphan_image`。第一条是这次的关键——写死 png 时它拿到的是 `None` 而不是报错，**静默失败只有测试能钉住**，靠跑命令只能看到下游的 40007。

**证据：** 2026-12-13 复现：一篇用 `<slug>.cover.jpg` 作封面的照片文章（本地 `output/`，未提交），frontmatter 无 `cover:` 时 `update-draft` 报 40007，加 `cover: index.cover.jpg` 后成功。修复后 `cargo nextest run --all-features` → **1659 passed / 1 skipped**；`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清。

**可迁移的部分：** 「找不到就返回 None」和「找不到就报错」是两种失败形态，混用时外部只能看到下游的报错，而报错文本指向的是一个完全正确的字段（media_id）。排查这类问题时先问一句：这个调用有没有可能静默返回空？再看报错本身。

## 2026-12-13 两份 JSON 清单漂移复发：help notes 承诺的后置 `--json` 被解析器拒绝

**现象：** `moonpub cover-safe-zone <article.md> --json` 报 `unknown option: --json`，而 `moonpub help cover-safe-zone` 的 notes 明写 `--json gives a structured verdict for agents`，`Command::CoverSafeZone` 也在 `has_structured_json_output()` 里声明了结构化输出。声明、文档、行为三方都说「支持」，只有解析器不认。同一个缺陷的另一个实例是 `cover-gallery`：同样声明结构化输出、同样不在解析清单里，只是它的 notes 没提 `--json`，所以更隐蔽。

**根因：** 「是否输出结构化 JSON」（`Command::has_structured_json_output()`）与「解析器是否剥掉后置 `--json`」（`cli::supports_subcommand_json()`）是两份互不相干的清单。2026-11-17 那条记录已经点名过这四份清单，当时把自指测试改成读测试模块里手抄的 `JSON_CAPABLE` —— 修的是「测试别再自证」，没修「清单本身有两份」。`cover-gallery` / `cover-safe-zone` 是后加的命令，加的时候只补了行为清单；手抄副本与实现一起漏掉同一个新条目时，桥接测试永远绿。

**修复：** `supports_subcommand_json` 改为读一份 `pub(crate) const SUBCOMMAND_JSON_COMMANDS`，解析器与测试共用同一份数据；补进 `cover-gallery` / `cover-safe-zone`；删掉测试模块里手抄的 `JSON_CAPABLE`。

**防复发：** 三条守卫从三个方向夹住同一个不变量：`notes_that_advertise_json_accept_the_trailing_spelling`（notes 里出现 `--json` 的命令必须在解析清单里，来源是 `help::COMMANDS` 这个独立真源）、`cover_commands_accept_the_trailing_json_spelling`（notes 没提 `--json` 的那两个由显式断言钉住）、`trailing_json_is_stripped_for_every_machine_readable_command`（改为真跑 `Options::parse([name, "--json"])`，只把 `UnknownOption("--json")` 判为失败，缺位置参数的 `MissingValue` 不算）。`docs/ARCHITECTURE_BOUNDARIES_ZH.md` 里点名 `JSON_CAPABLE` 的那句红线同步改成新结构 —— 红线指向一个已不存在的常量，就是本文件 2026-12-12 那条「文档声称了一个不存在的守卫」。

**证据：** 2026-12-13 复现：修复前 `cover-safe-zone <article> --json` → `unknown option: --json`；修复后同一条命令返回结构化 JSON、exit 0。受控变异（从清单删掉 `"cover-safe-zone"`）→ 两条新守卫同时变红，还原后全绿。`cargo nextest run --all-features` → **1674 passed / 1 skipped**（被测树含另一会话未提交的 `src/property_tests.rs` / `src/radar/scrape.rs` 改动）；`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清。

**可迁移的部分：** 同一件事存两份清单时，「把测试改成读共享常量」只消除了自证，消除不了两份清单本身 —— 两份一起漏掉同一个新条目，桥接测试照样绿。判据必须挂到第三个独立来源上（这里是 help notes 与命令的行为声明）。另外这类缺陷的报错很轻（一个 `unknown option`），代价却不是「少一个功能」：notes 承诺落空之后，人会以为这个命令本来就没有结构化输出，于是退回人工读文本。

## 2026-12-13 pre-commit 的 typos 钩子自动改坏接口参数名：`pn` 变成 `on`

**现象：** 提交 `src/bili/` 时 pre-commit 的 `typos` 钩子 Failed，并打印 `files were modified by this hook` —— 工作区里 `src/bili/client.rs` 的 `popular` 接口 query 参数 `pn`（page number）已被改成 `on`，`src/bili/cli.rs` 里一条测试故意写错的子命令 `serch` 被改成 `search`。提交被中止，改动已经落盘。

**根因：** crate-ci/typos v1.47.2 的 pre-commit hook 默认带写盘，词典把两三个字母的短标识符判成错字：`pn` 是 `on` 的「错拼」，`serch` 是 `search` 的「错拼」。前者是 B 站 `popular` 接口的真实参数名，改掉之后就是一个静默错误的真实请求；后者是断言「未知子命令被拒」的测试输入，改对了那条测试就失去意义。`_typos.toml` 当时只登记了 hex 串与 `flate2`（同一类事故，2026-11-29），没覆盖短参数名与故意错拼。

**修复：** 先 `git diff` 看钩子改了哪些文件，`git checkout -- <被改文件>` 从 index 还原（index 里是自己 add 的正确版本），**不**把钩子的修改结果 add 进去；在 `_typos.toml` 的 `[default].extend-ignore-re` 里补 `"\\bpn\\b"` / `"\\bserch\\b"` 并写明理由，重新 add 后提交，`typos` 转 Passed。

**防复发：** `_typos.toml` 的注释写「为什么不能改」，不只写「改了什么」。新增两三个字母的短参数名 / 缩写、以及故意拼错的负向测试输入时，同步登记 `extend-ignore-re`（TOML 双引号里 `\b` 要写成 `\\b`）。

**证据：** 2026-12-13 实测：第一次 `git commit` 被 typos 拦下，`git diff` 显示 `("pn".to_owned(), ...)` → `("on".to_owned(), ...)`、`args(&["serch"])` → `args(&["search"])`；还原并登记后第二次提交通过。提交树 `2b8086f` 在 detached worktree 上 `cargo nextest run --all-features` → 1655 passed / 1 skipped。

**可迁移的部分：** 钩子报「文件被改过」时，先看它改了什么再决定还原还是接受 —— 自动改写可能把一个真实接口的参数名改成错值，而这种错误不会有任何测试变红（`on` 一样能发出请求，只是参数名错了）。两三个字母的短标识符与故意拼错的测试输入是这类钩子的高危区。

**复现（2026-12-14，同族又中两次，并且暴露了「改措辞」这条路的边界）：** 第五次是本轮新写的 `docs/RECOMMENDED_WORKFLOWS.md` 里 `PNG` 的复数形态 `PNGs` —— 单个 `PNG` 不红，红的是那两个字母组成的子串被当成错拼。当时选了**改措辞**（`PNG files` / `PNG output`），没动白名单，`typos` 转绿。但紧接着写 `PROGRESS.md` 与 `writing/operations/` 的记录时，结论本身要求原样写出被误纠的那个词（「字典把 `PNGs` 的前两个字母纠掉了」不写出词就不可复算），同一个 token 第二次回来 —— 于是只能照同日 `THM` 的先例（`36e15df`）给 `extend-ignore-re` 加一条**只匹配该复数形态**的精确项，不放开 `PNG`。第六次更隐蔽：加完白名单复跑仍红，因为正文里描述这次误伤时裸写了那个两字母的大写形态，而 `extend-ignore-re` 是**大小写敏感**的，已有的 `\bpn\b` 盖不住它 —— 改成「前两个字母」的说法才干净。

**由此补一条判据：** 这类误伤有两条修法，边界是「这个词是不是结论的一部分」。不是（散文里泛指产物）就改措辞，别为省一个字去扩大白名单；是（要指名哪个词被误纠、谁是真实标识符）就只能精确放行，并且**加完必须复跑 `typos` 数错误条数**（本轮 4 → 2 才证明那条正则真的生效），不能假设写进配置文件就生效 —— 大小写、边界锚点邻接的是什么字符、TOML 双引号里 `\\b` 的反斜杠层数，任何一处错都是「白名单写了但没生效」。

## 2026-12-13 忽略规则只认原名，改名备份全漏：面板上 549 个「未提交」其实是机器产物

**现象：** IDE 源代码管理面板显示 549 个变更，看着像一大批活没提交。同一片工作区 `git status --porcelain` 只有 25 条（16 改 + 9 未跟踪）——两个数差了 20 倍。

**根因：** 三层叠在一起。① **口径不同**：面板按展开后的文件计数（等价 `git status --porcelain -uall`），未跟踪目录会被摊平成每个文件；`git status --porcelain` 一行只算一个目录。② **规则只认原名**：`.gitignore` 写的是 `/mutants.out/`，而排查变异测试时会把它改名留档（`mutants.out.old/`、`mutants.out.copy_risk-backup/`），改名那份完全逃过规则，实测 202 个产物文件全被当成待办。③ **IDE 缓存从未登记**：`.qoder/repowiki/` 266 个生成文件不在任何规则里。顺带还有个隐私边界：`.env.tmp` 对 `git add .` 是可见的（只写了 `.env`）。

**修复：** PR #333（`11678b9`）补三条：`/mutants.out/` → `/mutants.out*/`、`/.qoder/*` 加 `!/.qoder/rules/` 与 `!/.qoder/commands/`、新增 `.env.tmp`。`.qoder` 那条不能偷懒写成 `/.qoder/`：git 不会进入被忽略的目录，父目录一封，将来提交的项目级 rules / commands 会被静默吞掉——所以用 `/*` 再逐条 re-include。

**防复发：** 写忽略规则时先问一句「这个名字下面会不会有改名变体」，有就写通配前缀而不是字面目录名。改完必须在一次性 `git init` 仓库里对**每种形状各摆一个文件**，用 `git check-ignore -q <path>` 逐条判「该拦的拦住、不该拦的还看得见」——只看 `git status` 数字变小不算验证，反向用例（`rules/`、`commands/`、`.env.example` 仍可见）才是那条 `/*` 写法的唯一证据。

**证据：** 2026-12-13 实测归类：`.qoder` 266 + `mutants.out.copy_risk-backup` 137 + `mutants.out.old` 65 + `writing` 60 + 其余 20 = 548。自测表：`repowiki/zh/a.md` IGNORED、`mutants.out.old/log/1.log` IGNORED、`mutants.out.copy_risk-backup/diff/2.txt` IGNORED、`.env.tmp` IGNORED，而 `.qoder/rules/project.md` / `.qoder/commands/x.md` / `.env.example` 保持 VISIBLE。**自测第一次是错的**：`cp ../../.gitignore .` 从测试树相对取到了主工作区的旧规则，于是 `mutants.out.old/` 报 VISIBLE——那轮测的是 bug 本身而不是修复，换成改后的文件重跑才得到上表。**另有一条必须说清的边界**：规则落在 main，主工作区仍显示 548，因为它在 `codex/bili-image-post-metadata` 分支上、那份 `.gitignore` 还是旧的；忽略规则只对取到它的树生效。

**可迁移的部分：** 「有多少个未提交变更」不是一个可比较的数字，先问它是按路径还是按展开文件；面板把机器产物算成待办时，先按顶层目录 `| cut -d/ -f1 | uniq -c` 归一遍类，再判断有没有真活——这一步花 10 秒，能省掉一次「以为欠了几百个提交」的返工。同理，改名留档是排查现场的自然动作，忽略规则要按前缀写，不然每留一份档就多冒出一批幽灵文件。适用边界：任何有「改名备份」习惯且 IDE 会往工作区写缓存的仓库。

## 2026-12-13 提示里写着 `theme: letter`：AI 草稿会把用户否决过的暖黄底带进文章

**现象：** 读 AI 草稿链路时发现 `src/ai_workflow.rs` 的飞书秒记分支让 AI 在 frontmatter 里优先写 `theme: letter`，而 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 第 43 行写的是 `theme: mist`（`letter` 属禁用黄色系），`docs/USER_GUIDE.md:217` 与 `README_zh.md:586` 也都是 `mist`。代码与红线、文档三方不一致，且没有任何测试会红——提示是字符串，不经过任何主题校验。

**根因：** 2026-11-29 那轮把「禁用黄色」从散文收拢成一份判据（`src/theme.rs::YELLOWISH_THEMES`）时，数的是数得出来的消费者：安装向导、`layout-recipes` 的推荐位与文档可抄示例、`cover` / `ship` 的隐式回退提示，并把 `README_zh` / `USER_GUIDE` / `AGENTS` 里教用户用被禁主题的活文档一并改掉——**漏了代码里的 AI 提示字符串**。那句 `theme: letter` 是 2026-07-06 接入口述随记配方时写进去的（`PROGRESS.md` 当天的条目有记），它既不经过 `Theme::is_known_name`，也不经过任何配色判断，AI 照抄就落进草稿，用户拿到的是一篇暖黄底的文章，而工具全程不报错。

**修复：** 提示改成 `theme: mist`，并新增守卫 `feishu_hint_never_guides_a_yellowish_theme`：扫提示里所有 `theme: <名>`，判据从 `theme::YELLOWISH_THEMES` 取（不另抄第二份清单），并断言至少命中一个主题名，避免守卫退化成恒真。同一轮把「动笔前判断」提示段（`src/ai_brief.rs::PRE_WRITE_BRIEF`）接进 `write` / `draft-from-inbox`，那段提示显式写着「不要替用户决定 theme / cover_style / cover」。

**防复发：** 红线加一条：提示里若要出现主题名，判据一律从 `YELLOWISH_THEMES` 派生；`AGENTS.md` 的配色红线段从「三个消费者」改成四个，把两条 AI 提示守卫（`feishu_hint_never_guides_a_yellowish_theme` / `brief_never_names_a_yellowish_theme`）列进去；`invariants.toml` 登记 id=54。

**证据：** 2026-12-13 在 worktree `target/wt-brief`（分支 `feat/ai-style-brief`，基于 `origin/main` `008725c`）实测：全仓 `grep -rn "theme: letter"` 只命中 `src/ai_workflow.rs` 那一处及其测试断言（改后只剩断言里的负向检查与注释），其余 `docs/USER_GUIDE.md:217` / `README_zh.md:586` / `src/quote.rs` / `src/memoir.rs` / `src/photo_article.rs` 都是 `mist`；`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` exit 0。

**可迁移的部分：** 「判据收拢成一份常量」只收拢了当时数得出来的消费者；第四个消费者（这里是 AI 提示文本）如果没被一起登记，就会安静地绕过整条红线——因为它根本不经过那个常量的判断。给字符串型配置 / 提示做清理时，先问「这份清单还有谁在读」，别只数已经改过的那几处；同理，只改文档不改代码里的同款字符串，等于把同一条红线留了一个不报错的洞。

## 2026-12-13 发版闸只问「合不合规」，不问「有没有内容」：净新增 0 的幻影发版 PR

**现象：** v0.4.50 发完 98 秒，release-please 又开了一个 `chore(main): release 0.4.51`（#349）。它只改 5 个版本元数据文件、CI 全绿、`scripts/release-pr-check.sh` 当时四道判定（纯版本 PR / 证据新鲜 / CI 真跑过 / 必绿检查齐）全部放行——但它的 CHANGELOG 新增段有 189 条 bullet、184 个去重 commit，逐个 `git merge-base --is-ancestor <sha> v0.4.50` 全部为真：**这个版本净新增 0 条内容**，合下去就是发一个空版本外加把已发布历史重列一遍。同一形状 2026-12-11 在 #342 上出现过一次，当时靠人工识别 + 等它自愈过去，没留下任何机器判据，于是两次发版之内原样复现。

**根因：** 两层，都有 run 日志原文。

① **release-please 自己的锚点在同一次 run 里丢了**。run `49075689389`（06:15:12Z 起，由 #346 的合并提交点火）先建 release/tag（`created_at=06:15:23Z`，当时仍是 draft，06:26:51Z 才 publish），84 秒后接着算下一个发版 PR，日志里两个锚点来源同时落空：

```
✔ No latest release found for path: ., component: , but a previous version (0.4.50) was specified in the manifest.
⚠ No latest release pull request found.
✔ Considering: 446 commits
```

manifest 明明写着 0.4.50，但它查的是「latest release」——刚建的那条还是草稿、不算 latest；「latest release pull request」也没有（上一版是 squash 合并，PR 已关）。两条都落空后它退回配置里的 `bootstrap-sha`（`88007ace`，2026-10-29 之前）整部重算。实测对照：`git log --no-merges 88007ace..v0.4.50` 里 user-facing 类型（`feat|fix|perf|refactor|revert`）共 179 条，**全部**是 #349 那 184 个 sha 的子集（差集 0），段里最早一条是 2026-10-29 的 `fix(push):`——「回退到 bootstrap」不是推测，是集合算出来的。

② **我们的闸只看形式，不看内容**。一个空 PR 在「只改元数据吗 / CI 绿吗 / 必绿齐吗 / 证据新鲜吗」四条上都是满分——**形式判据对「这个版本到底有没有新东西」是恒真的**。这是本轮真正的失误：#342 那次已经知道 release-please 会犯这个毛病，处置却是「人工盯一次」，没把它变成判据。

还有一条本轮顺带纠正的**错误结论**：上一条记录写着「往 main 推提交后 release-please 会以 tag 为锚点重算同一个 PR（#342 即此路径）」。run `49078338749`（06:46:25Z，head=833bf7c，即 #350 那个 `docs(progress):` 提交落地后）证明这个自愈**不会自动来**：

```
✔ Considering: 1 commits
⚠ No user facing commits found since 2d0f068c369e710805f40b125fa181fb01d26f0a - skipping
```

它锚点找对了（`2d0f068` = v0.4.50），但因为 `.release-please-config.json` 把 `docs` / `chore` / `test` / `ci` / `style` / `build` 全设成 `hidden`，这类提交不算 user-facing，于是直接 skip，#349 的 head 一直停在旧基线。要触发重算，必须往 main 上落一个 `feat`/`fix`/`perf`/`refactor`/`revert` 类型的提交——所以本轮这个门禁修复本身就以 `fix(gates):` 提交，既是修复也是重算的点火。

**修复：** `scripts/release-pr-check.sh` 加 1c，三条纯 git 判据，任一命中 exit 4、缺本地数据 exit 3 而不是跳过：

- **幻影**：上一个 tag 之后 main 上只有 release-please 自己的 `chore(...): release` 提交；
- **落后**：live base tip 不是 PR head 的祖先（合进去会漏掉刚合入的工作，这正是 #349 今天的状态）；
- **重列**：新版本段里引用的 sha 是上一个 tag 的祖先（changelog 在把旧活当新活卖）。

判据读 `git show <head>:CHANGELOG.md` 里新版本那一段，不读 PR 的 diff（`gh` 报的 `.base.sha` 在 PR 创建后就冻结了，实测 #349 在 main 已推进到 833bf7c 之后仍返回 2d0f068），也**不要求段非空**——隐藏类型的新版本段本来就可以一条 bullet 都没有，拿「段里有没有条目」当判据会误伤。同时补 `.gitignore` 一条 `/.moonpub/trends.jsonl`，并把 smoke 的 `--config` 纪律在 `docs/RELEASE_CHECKLIST.md` 里写清「只读命令也算」。

**防复发：**

- 闸自带负向证明：`./scripts/release-pr-check.sh --selftest` 用一次性合成仓库跑 5 个场景（幻影→4、落后→4、重列→4、正常→0、sha 取不到→3），和 `check-gates.sh` / `check-invariants.sh` 同一个规矩——**没见过自己变红的门禁只是一个猜测**。合成仓库里发版提交必须建在 detached HEAD 上，否则它落在 main 上，测的就不是「PR head 分叉」这个形状了。
- `docs/RELEASE_CHECKLIST.md` 同步退出码（新增 `4`）与处置口径：**往 main 落一个 user-facing 提交让 release-please 重算**，不要手改发版 PR 的 CHANGELOG（改了下一轮 run 照样覆盖，还会掩盖锚点问题）。
- 泛化一条：**凡是「形式全绿但内容可能为空」的自动化产物，判据里必须有一条直接问内容**。CI 绿、只改元数据、按钮可点，三者叠加能骗过一道又一道闸，因为它们问的都是包装而不是货。

**证据：** 2026-12-13 实测。合成仓库：`--selftest` 五条全过且**原因行各不相同**（临时去掉 `expect` 的输出重定向逐条核对，确认不是同一个 fallback 在假装成功）；真实 PR：`./scripts/release-pr-check.sh --pr 349` 在「只改版本元数据 ✓」「FRESH: 1747 测试 / 82.12%」之后报 `content: 发版 PR 落后于 main（833bf7c 不是 7439bdc 的祖先）`、exit 4，并且是在批准任何 CI run 之前就拦下。锚点集合：`88007ace..v0.4.50` 的 179 条 user-facing 提交 ⊆ #349 的 184 个 sha。tag 完整性复核：远程 `v0.4.50` 是带注释 tag 对象 `3f2c7b41`，`v0.4.50^{commit}` = `2d0f068`（release 提交），release `published_at=06:26:51Z`。

**可迁移的部分：** 「它上次也这样，等等就好」不是一个处置方案——那是一句关于某个第三方系统行为的假设，而假设可以用一行 run 日志证伪（本轮就证伪了自己写的自愈结论）。凡是依赖外部自动化的自愈路径，要么找到它的判定日志确认触发条件，要么在本地把它需要的那个条件做成门禁。同理，一个「已经人工确认过两次」的问题如果第三次还在，那缺的不是注意力，是判据。

## 2026-12-13 冲突的 PR 不会触发 `on: pull_request`：查了一整圈 CI 配置，最后发现它只是 dirty

**现象：** PR #351 创建于 08:13:05Z，到 08:29:50Z force-push 为止**一个 run 都没有**。`gh pr checks 351` → `no checks reported`；`actions/runs?branch=feat/radar-velocity` → `total_count: 0`；`?head_sha=7518cf6` → 0；`commits/7518cf6/check-runs` → 0；PR 的 `statusCheckRollup` 是空数组。同一时段 `fix/release-pr-content-gate`（08:23:55）、`release-please--branches--main--components--moonpub`（08:27:19 / 08:36:07）的 `pull_request` run 都正常跑完——**触发机制本身没坏**。

**走过的弯路（全是排除法，没有一条是正判据）：** `.github/workflows/` 与 main 逐字节一致（`git diff origin/main -- .github/workflows/` 为空）；`actions/permissions` → `{"enabled":true,"allowed_actions":"all"}`；6 个 workflow 全部 `active`；`git ls-remote origin refs/heads/feat/radar-velocity` 的 SHA 与 PR `headRefOid` 一致；PR 不含任何 workflow 文件改动（`gh pr diff 351 --name-only` 12 个文件）；不是 fork（`isCrossRepository: false`，作者是仓库 owner）。这些每一条都“正常”，于是排查在原地打转。

**根因：** `build.yml` 是裸 `on: pull_request`，GitHub 为该事件准备的是 PR 的 **merge ref**（`refs/pull/N/merge`）。#351 自创建起就是 `mergeable: false / dirty`，GitHub 生成不出 merge commit，于是**没有 merge ref，workflow 无从调度**。判据只有这一个，其余都是噪音。

**判据是一组可证伪的对照，不是一句解释：**

| PR | mergeable | `refs/pull/N/merge` | run |
| --- | --- | --- | --- |
| #353 | `true` / blocked | `822d6709` 存在 | 创建后 4 秒（08:36:03 → 08:36:07） |
| #351（修前） | `false` / dirty | **不存在**，只有 head | 零 |
| #351（rebase 后） | `true` / blocked | `4044edeb` 出现 | 0 → 1 |

最后一行是**预测被证实**：rebase 消掉冲突后 merge ref 立刻生成、run 数从 0 变 1，因果链闭合。

**修复：** rebase 到 `origin/main`（`de9c35c` v0.4.51 + `015e8be` #352）。冲突只有 `PROGRESS.md`，两个提交各撞一次。第二个冲突的解法有据：两 stage 末行逐字节相同（2657 字符），差异只在 ours 多出的 2 行正是 main 新条目，所以取 `ours`——0 冲突标记残留、main 条目在、我的条目在、相对 main 恰好 +2 行。

**防复发：**

- `gh pr checks` 报 `no checks reported` 时，**第一步看 `mergeable` 和 `refs/pull/N/merge` 在不在**，不要先查 workflow 文件 / Actions 权限 / 分支 SHA——本轮这三项全部正常，它们只提供“排除”不提供“定位”。
- “这个 PR 到底跑没跑”的可靠判据是 `git ls-remote origin 'refs/pull/<N>/*'` 有没有 `merge` 这一行，加上拉最近一页 run 在**客户端**按 `head_branch` 筛。后者不是多余的：本文 2026-11-30 那条补正实测过 `?head_sha=` 对 `pull_request` 事件比对的是**合并提交**而非 run 自己的 `head_sha`（#279 的 run `46356770692` 存在，`?head_sha=` 却返回 0）。本轮若只信 `?head_sha=`，拿到的 0 无法区分“真没有”和“过滤器语义不对”；我是拉了 100 条 `pull_request` run 逐条看 `head_branch` 确认 `feat/radar-velocity` 从未出现，所以这次的 0 是真 0。
- 那条补正的诊断文案写过“必要时重新 push 一次”。**冲突状态下重新 push 只会得到同一个 dirty 状态、同样不触发**——本轮真正的解是 rebase。推而广之：给“没跑”开的处方要对着根因开，不要对着症状开。
- 与本文 2026-11-22「CI 全绿，锁文件里却躺着一个已知漏洞」那条是同一类误判的两个方向：那条是“CI 跑过了但结论已过期”，这条是“CI 根本没跑”。两者都说明**“绿”和“跑过”是两个独立事实**，缺一不可。

**证据：** run `49089780849`（head `97ea705`）5 道 checks 全绿——coverage 1m11s / test 1m17s / windows-smoke 2m11s / msrv 22s / secret-scan 9s；`mergeable: true` / `mergeStateStatus: CLEAN`；merge commit `3de37c77`，`merged_at=2026-12-13T09:02:34Z`。rebase 后 `git diff 7518cf6 HEAD -- src/` 为空（src 逐字节未变），所以上一轮的变异测试结论可迁移、不必重跑 39 分钟。

**边界：** 「冲突 PR 没有 merge ref ⇒ `on: pull_request` 不调度」只在本仓库 #351 / #353 这一组对照上验过（外加 rebase 后 0→1 的那次预测），没有做跨仓库验证；别的仓库若给 workflow 加了 `pull_request` 之外的触发条件、或用 merge queue，结论可能不同。

**可迁移的部分：** 排查自动化系统时，“每一项都检查过了、每一项都正常”是最容易骗到自己的状态——排除法能证明“不是它”，永远证明不了“是它”。真正的判据是找一个**同类的、行为不同的对照样本**，用它把假设变成可证伪的预测（“如果根因是缺 merge ref，那么消掉冲突后 merge ref 就会出现、run 数会从 0 变 1”），然后去验。本轮前面查的六项都只是排除，只有 `#351 vs #353` 的 merge ref 对照和最后那次 0→1 是证据。

## 2026-12-13 自己插入的代码会静默打漂别人刚重钉的 `exclude_re` 坐标；顺带纠正一个计数口径

**现象：** 本分支在 `src/radar/scrape.rs` 插入 `youtube_views`（约 +35 行），而 main 上 #348 刚重钉过 9 条 `exclude_re` 坐标，其中 6 条因此失配。**cargo-mutants 对失配不报任何错**——`exclude_re` 不命中只是让本该被排除的变异体重新出现在 `--list` 里，进而在跑测试时被报成“存活”。如果不去核对，会被当成“又有 6 条等价变异体要写进排除表”，方向完全反了。

**根因：** `exclude_re` 钉的是 `file:line:col` 绝对坐标，任何在目标函数之前插入或删除行都会让坐标整体位移；而排除规则是纯正则、不带“这条规则有没有命中过”的反馈。这是一个**静默失效的守卫**：它看起来还在，作用已经没了。

**修复：** 按 `./scripts/mutants.sh --list --module radar` 的真实输出重钉 6 条（`800:15`→`835:15`、`784:55`→`819:55`、`585:18`→`620:18`、`605:48`→`640:48`、`619:60`→`654:60`、`623:28`→`658:28`），注释里引用的 `784:55` / `784:31` 同步改成 `819:55` / `819:31`，头部补一段说明。`taplo fmt --option reorder_keys=true --check` 通过。**这里必须是脚本版**：脚本把 `--module radar` 展开成 `--file src/radar.rs` + `--file src/radar/**/*.rs`（`scripts/mutants.sh` 第 129-138 行），裸 `cargo mutants --list --module …` 根本不是合法组合（见下面补正）。

**两个方向都要验，只验一个方向不够：**

- **排除生效**：6 条**完整排除项**（含变异描述，不只是坐标）在 `--list` 里各出现 0 次。
- **没有排宽**：同坐标的**兄弟变体**仍在列表里共 9 条（`835:15` 的 `==` / `>`、`819:55` 的 `-`、`620:18` 的 `==` / `>`、`640:48` 的 `-`、`654:60` 的 `/`、`658:28` 的 `==` / `<`）。

只看坐标会误判：重钉后这 6 个坐标在 `--list` 里仍出现 9 次，若把这当成“没排上”就会去改一份本来正确的配置。

**防复发：**

- 任何改动 `src/` 的分支，push 前跑一次 `./scripts/mutants.sh --list --module <m>`，把条数与 base 对比——**凭空多出来的条数就是失配的坐标数**。本轮第二次 rebase 后又核了一次（main 那两个提交没碰 `scrape.rs`，条数不变），这条纪律在本轮救了两次。
- **计数口径要跟脚本同口径**：`mutants.sh --list` 的输出带 3 行头部（`cargo-mutants 27.1.0` / `范围：src/radar` / `模式：模块`），用 `wc -l` 会多数 3。脚本自己用的是 `grep -c '^src/'`（见 `scripts/mutants.sh` 第 191 行），复核时必须用同一个口径。本轮我一度报过 555 与 561 两个数，差值 6 是对的（头部队数相同），但绝对值各偏大 3——真实是 **552** 与 558。
- 空结果先证明查询跑通了再采信：本次 `--list` 的非零总量（552 行 `^src/`）就是“查询跑通”的前置断言；如果这个数是 0，那说明参数拼错或范围给错，而不是“全部已被排除”。

**顺带补正本文另一条（并行 + 共享 target 那条的第 ⑧ 点）：** 它写的是「裸 `--module` 只打 Usage 并以 0 退出」。cargo-mutants 27.1.0 实测：报 `error: unexpected argument '--module' found`、**自身 exit=1**、stdout 为空（stderr 共 7 行）。所以「以 0 退出」这句是错的，真正危险的机制在管道后面：`cargo mutants --list --module radar 2>/dev/null | wc -l` 拿到 0 且**管道退出码是 0**，`… | grep -c '^src/'` 拿到 0（管道退出码 1）——两种写法都会让「0 命中」看起来像「全部已排除」。判据因此不能是计数本身，必须先证明查询跑通：同一棵树、同一口径下脚本版给出 552 行 `^src/`。

**边界：** `--list` 只能证明“排除规则命中了它想命中的那一个变异体、且没误伤同坐标的兄弟”，**不证明覆盖充分**——被排除的变异体是否真是等价变异，仍然要靠人读代码判断。本轮没有新增任何 `exclude_re`，13 条存活变异体全部按真实覆盖缺口补了测试。

**证据：** 在干净 worktree（`a426ef6`）上 `./scripts/mutants.sh --list --module radar 2>/dev/null | grep -c '^src/'` = 552（`wc -l` = 555，差 3 是脚本头部）；6 条完整排除项各 0 次、9 条兄弟变体仍在（`835:15` 的 `==` / `>`、`819:55` 的 `-`、`620:18` 的 `==` / `>`、`640:48` 的 `-`、`654:60` 的 `/`、`658:28` 的 `==` / `<`）；`./scripts/mutants.sh` 抓住 97 / 存活 0 / 超时 0 / 无法变异 12（`mutants_exit=0`），测试数 1769 → 1773 passed / 1 skipped。**552 绑定这棵树**：`--list` 列的是当前工作树的源码，同一条命令在另一棵树上得到 418——那棵在 `codex/bili-image-post-metadata` 分支上，`src/radar` 相对 origin/main 落后很多（`velocity.rs` 整个不存在、`scrape.rs` 差 981 行），`.cargo/mutants.toml` 与 `src/radar/scrape.rs` 还带着别的会话的未提交改动。复核计数前先确认分支与工作区。

**复现（2026-12-14，同一批坐标第四次漂）：** 合并 `origin/main`（落后 56 个提交）后，main 那 9 条 `scrape.rs` 排除**一条都没命中**。7 条是纯位移（main 自己加了 `youtube_views` 一批，本分支又在 fetch 链路前面加了 `PlaywrightAttempt` / `CommandRunner`，叠加后 `find_open_tag` / `extract_from_feed` / `extract_from_html` 一律 `+213`、`default_search_url` `+22`），按上面的口径重钉就行：`cargo mutants --list --file src/radar/scrape.rs` 从 260 → 253，7 条完整排除项各 0 命中，同坐标兄弟仍在（`1048:15` 的 `==` / `>`、`871:28` 的 `==` / `<`）。**另外 2 条不是「该重钉」而是「该删」**：它们排除的是 `try_playwright_cli` 的「环境门控」分支，而本分支把这个函数重构成了可注入 runner 的 `try_playwright_cli_with(url, runner) -> PlaywrightAttempt`，函数名与返回类型都不存在了，那两条早已是恒不匹配的死条目。删之前要证明新的 3 个变异体不需要排除：`271:5` 整函数替换成 `Default::default()` 因 `PlaywrightAttempt` 未实现 `Default` 而编译不过（unviable）；`285:8` / `299:8` 两条 `delete !` 用手工注入复现（改源码 → `cargo nextest run --all-features 'radar::scrape'` → 还原），两条都 FAILED，而抓住它们的**不是**那三条 `playwright_*` 命名的测试，是 `a_successful_attempt_names_the_backend_that_served_the_page`——功劳别记错对象。

**这条的新形状是：漂移有两种，在 `--list` 里却长得一模一样。** 坐标漂（改坐标就行）与前提漂（必须删排除并重新实证），都只表现为「凭空多出一条」，只看条数分不开；所以重钉前第一个问题不是「它现在在第几行」，而是「这条排除描述的还是同一件事吗」。附带一条：`excluded_equivalent_mutants_keep_their_premises` 只钉了那 5 个等价事实，不含被删的两条，所以删排除不会让它变红——**「有前提测试」不等于「所有排除项都在测试覆盖内」**，前提变了还是得人去看。

## 2026-12-13 发版闸自己制造了一个死锁：「落后」判据不看提交类型，而清场所需的重录恰好是 hidden 型

**现象：** 同一条命令 `./scripts/release-pr-check.sh --pr 353` 在一小时内给了三种答案。站在 `de9c35c` 上它是 `content: refs/tags/v0.4.51 之后 main 上只有 release-please 自己的提交` + exit 4（幻影，真拦截）；`feat(radar)` 经 `3de37c7` 落 main 后它变 `content: 3 个新提交，段内无重列 ✓` + exit 3（只剩一个被 `action_required` 扣住的 run）；等 #354 / #355 两条 docs PR 合进去，我在 `ffea9c7` 上重跑，它又退回 exit 4，原因行换成 `发版 PR 落后于 main（ffea9c7… 不是 652923a… 的祖先）`。而 #353 当时唯一的其它阻塞是 `evidence.json` STALE（#351 合了 `src/radar/**` 没重录），清除它的唯一手段是一个 `chore(evidence)` 提交——恰好也是 hidden 型，只会把 main 推得更远。

**根因：** 三条判据用了三套不同的「什么叫新东西」。

- 幻影判据数的是 `grep -cvE '^chore\([^)]*\): release '`，即除 release-please 自己的提交外全算，`docs` / `test` / `chore(mutants)` 都算「新工作」；
- 落后判据完全不看类型，`merge-base --is-ancestor` 失败就红；
- release-please 的真实语义是第三套：只有 `.release-please-config.json` 的 `changelog-sections` 里**非 `hidden`** 的 type 才会让它重算并移动 PR head，其余类型它锚点找对也只打印 `No user facing commits found … - skipping`。

用一份与上游触发条件不一致的口径去要求上游的产物，得到的就是不可满足条件：只要 main 还在接 docs 提交（这个仓库每天如此），发版 PR 永远落后。上一轮我把「推个提交就会自愈」的错结论改成「必须是 user-facing」，却没发现同一脚本里的落后判据在反着要求它——修了文案没修判据，等于把一个错口径换了个地方放。

**修复：** 三条判据收敛到一份常量，而不是各自内联正则。

- 新增 `RELEASE_VISIBLE_TYPES='feat|fix|perf|refactor|revert'` 与派生的 `RELEASE_VISIBLE_SUBJECT`，额外匹配 `^Revert "`（`git revert` 写的是 `Revert "feat: …"` 而不是 `revert: …`）；方向上宁可多红不可漏放。
- 落后判据只在 `head..base` 差集里存在 user-facing 提交时才 exit 4，否则打一行「差集全是不进 changelog 的 hidden 提交，不阻塞」继续；因为发版 PR 只改版本元数据（`ALLOWED_FILES` 那道闸已核），合进更新的 main 不会覆盖他人文件。补上 `git cat-file -e "$head_sha^{commit}"` 前置，取不到 head 时 exit 3，避免差集算成空集而把判据变成恒真。
- 幻影判据改成同一份白名单计数，顺手删掉 `grep -vE '^chore…release '` 这条特例（发版提交本身就是 chore 型）。
- exit 4 提示语里的类型列表改为从常量渲染，文案与判据不再各写一份。

**防复发：**

- `--selftest` 从 5 场景变 7 个（`4/4/4/0/3/0/4`）：场景 6 守收窄（落后但只差 docs 时必须绿），场景 7 守收窄的代价——它是唯一能隔离幻影判据的形状（PR head 建在 docs 提交之前、新版本段零 bullet），因为那里落后判据已收窄、重列判据因段空而抓不到。两个方向各自做过单点变异验证：去掉收窄只打红场景 6，把幻影计数条件改成恒假只打红场景 7。
- 白名单与 config 同源由 selftest 反向对账兜住：awk 抽 `changelog-sections` 里非 `hidden` 的 type 与常量比，不等就计 failure。第一版就抓到一次误报——`extra-files` 里的 `{ "type": "generic" }` 被当成 changelog 条目，改成只认同行含 `"section"` 的行；若将来 config 改成每键一行的排版，解析会得空集从而报红，失败方向是保守的。
- 泛化一条：**凡是与外部自动化对账的门禁，判据必须建立在那个自动化真实的触发条件上**，而这个条件要去它的运行日志里读，不能从「看起来合理」的集合推。本轮两处误报（自愈文案、落后判据）根子是同一个：拿我以为的 release-please 行为当事实，而不是拿它打印的那行 `skipping` 当事实。

**证据：** 2026-12-13 实测。`--selftest` 7 场景全绿 + `bash -n` 通过；三个变异分别只打红对应场景（含一个失败变异：第一次 sed 同时命中 `new_work` 和 `missed` 两处，导致红的是场景 6 而不是场景 7，改用行号唯一定位重跑才算隔离成功）。真实 PR：改后在 `a426ef6` 上 `--pr 353` 得 `content: PR head 落后 main，但差集全是不进 changelog 的 hidden 提交，不阻塞` + `content: 1 个新提交，段内无重列 ✓` + exit 3，其中那个 1 逐条核对过：`git log --no-merges --format='%s' v0.4.51..origin/main` 共 6 条（`feat(radar)` × 1、`docs` × 3、`chore(mutants)` × 1、`test(radar)` × 1），白名单只给 1 条。

**可迁移的部分：** 一段自动化流水线的多个判据，如果各自内联「什么算有效变更」的判定，它们会在不同日子以不同方向坏掉，而且互相看起来矛盾（同一个 PR 上午绿下午红）。把这类判定收拢成一份常量并让测试反向对账它到真正驱动系统的那个配置，是唯一能阻止「修了文案没修判据」的做法。另一个可复用的诊断动作：同一条只读命令在同一份产物上跑三次拿到的三个答案，比任何一次单点结论都值钱。

## 2026-12-13 把已知缺陷记成「噪声」而不配门禁，它就在三个版本里各复发一次；顺带记两个让变异验证假绿的写法

**现象：** v0.4.52 发布完核对对外 CHANGELOG，发现 Features 段里 `**radar:** 新增 radar velocity 增速榜…` 出现了两行，分别指向 `3de37c7` 与 `fc670ea`。第一反应是「新登记的真实缺口」，并把它归因于「#351 用了 merge 合并而不是项目惯例的 squash」。两句话都是错的：① 同一件事 2026-12-13 已经写过两次（本文 v0.4.49 那条的防复发 ③、`docs/RELEASE_CHECKLIST.md` 的「另一种噪声」段），当时定性为「抽 SHA 时要避开」；② 扫全部 54 个版本段后，段内重复命中 `0.4.49` / `0.4.50` / `0.4.52` 三个（`0.4.5` 是另一成因：两条不同提交恰好同 subject），而 `v0.4.45..origin/main` 的第一父链上 merge 提交占 10/38——merge 才是实际常态，squash 反而是偶选。「惯例」是我推出来的，不是仓库里发生过的事。

**根因：** 两层。机制层——release-please 会拿 **PR 标题**给 merge 提交也写一条 bullet，标题等于分支里某条提交的 subject 时两行文字一模一样、sha 不同；两个 sha 都比上一个 tag 新，所以当时三条判据（幻影 / 落后 / 重列）全绿。反例佐证了机制：`#324`（11 条分支提交）不重复，因为它的 PR 标题是 `chore: land 11 pending main commits`，hidden 型那条根本不列出。流程层——**一条已知缺陷被记成「谁谁要注意避开」，而没有在「配门禁 / 显式接受 / 待办」三者里选一个，它就等于没记录**：不仅会复发（这里复发了三次），还会让下一个人重新推导一遍当成新发现，而仓库里同时存在两份说法。本轮我自己就是那个「下一个人」，而且没按 `AGENTS.md` 的要求先检索 `docs/ENGINEERING_LESSONS_ZH.md` 就宣布了新发现。

**修复：** 新增第四条判据 C4：`release-pr-check.sh` 把新版本段里每条 bullet 剔掉尾部 `([ref](url))` 链接后 `sort | uniq -d`，命中即 exit 4。顺手堵掉一个恒真分支：以前 `CHANGELOG.md` 里抽不到 manifest 宣称的那一段时，重列判据会因为无 sha 可环而静默打「段内无重列 ✓」，现在 exit 3。另留一条**显式、会打印出来**的放行 `RELEASE_ALLOW_DUP_BULLETS=1`：main 上已有的 merge 提交改不掉，release-please 每次重算都会把同样的重复再生成一遍，不留口子就是复刻 #357 刚拆掉的那类死锁。合并口径定成：**单提交 PR 用 squash，多提交 PR 保留 merge**（不是「一律 squash」），因为逐提交粒度是真实代价：`#324` 的 11 条分支提交在 `0.4.46` 段里产出了 7 条 bullet，squash 会压成一行。

**防复发：** ① 记录已知缺陷时必须三选一并写明（门禁 / 显式接受 / 待办 + 触发条件），只写「注意避开」不算记录；② 宣布「新发现」前先 grep 关键词（本轮欠的那道动作）；③ 闸的放行口子必须配一条 selftest 场景验证它**真能放行**，否则它是死代码，下一次改动删掉也没人知道；④ 新判据要能隔离——场景 8 的仓库形状让前三条判据全绿（段里有可见提交、head 就建在 base 上、两个 sha 都不是上一 tag 的祖先），只有 C4 会红；⑤ 变异验证有两个会让结论假的坑，见「证据」段。

**证据：** 2026-12-13 实测。`./scripts/release-pr-check.sh --selftest` → 10 个场景全按预期（`4/4/4/0/3/0/4/4/3/0`）。三个变异都先断言「文件字节真的变了」再看红的分布：M1（`if [ -n "$dup" ]` 改恒假）只红场景 8；M2b（空段守卫改成永不触发）只红场景 9；M3（放行比较值 `"1"` 改 `"never"`）只红场景 10。**两个失败变异先于成功被记下**：第一版 M1/M2 在 zsh 单引号里嵌 perl 的 `\\\$`，匹配串多了个真反斜杠，文件根本没改，selftest 全绿被我误当成「变异体存活」；第一版 M2 用 `${never_set_abc-}` 占位当「恒假」，但它展开为空串而 `-z ""` 为**真**，方向直接反了，结果是 5 个场景同时从各自期望值变成 3，看不出任何隔离性。真实历史数据直接喂判据函数（把 `release_content_check` 抽出来 source）：`0.4.52` 段 exit 4、`0.4.49` 段 exit 4（正是既有记录点名的那一处）、`0.4.51` 段 exit 0 作对照、带放行开关复跑 `0.4.52` exit 0；同轮发现并修掉了自己的一处输出矛盾（放行时末行仍打「无重复 bullet ✓」）。

**可迁移的部分：** 「写进文档」和「挡住它」是两件事，前者不产生后者；一条缺陷如果只得到一句提醒，它的默认结局是复发，而复发时最先受害的是信任那份文档的人——他会以为已经查过了。可复用的具体做法：每条已知缺陷入档时就决定它的守卫类型（机器闸 / 显式接受 + 理由 / 待办 + 触发条件），并让闸自带一条验证放行路径的测试。另一条方法学：变异验证的结论只有在「文件确实改了」与「红的恰好只有目标场景」两条同时成立时才算数，否则全绿可能只是你的 perl 转义在静默 no-op。

## 2026-12-13 `echo | xargs` 把带空格的文件名切碎，markdownlint 静默跳过——16 个页面一次都没被 lint 过

**现象：** 把 IDE 的 repowiki 导出导入 `docs/wiki/`（新增 `moonpub wiki import`，101 篇）后跑 `./scripts/lint-docs.sh --changed`，退出码 1、3696 条错误，但按文件统计只有 84 个文件报错，而 `docs/wiki/` 下共 101 篇——差 17。逐条比对后定位：16 个**文件名含空格**的页面一条错误都没有，而其中 `docs/wiki/API 参考/API 参考.md` 第 33 行确实有 3 个行尾空格（MD009）。守卫既没报错也没警告，它只是没检查这些文件。

**根因：** `lint-docs.sh` 用 `git diff --name-only` 取变更列表，再 `echo "$CHANGED" | xargs -r "$MDLINT" --no-globs`。xargs 按空白切分，`docs/wiki/API 参考/API 参考.md` 被切成 `docs/wiki/API`、`参考/API`、`参考.md` 三个参数；markdownlint-cli2 对不存在的路径**静默跳过**（实测 `Finding:` 行照打、`Linting: 0 files`、exit 0）。脚本里那条 `core.quotepath=false` 注释只解决了中文被转义成八进制的问题，没解决空格——两者是不同的失效模式，而后者失败得更安静。

**修复：** 列表改用 `git diff --name-only -z` 写入临时文件，`while IFS= read -r -d ''` 逐条读进 bash 数组，再 `"${MDLINT[@]}" --no-globs "${FILES[@]}"` 直接传参（不再经 xargs）。顺带把 `$MDLINT` 从字符串改成数组：回退到 `npx markdownlint-cli2` 时命令名是两个词，带引号的 `"$MDLINT"` 会被当成一个不存在的可执行文件。

**防复发：**

- 修完后 `Finding:` 行里带空格的完整路径原样出现，证明路径完整到达 lint；同一批文件此前的「零报错」是假绿。
- 生成物另加显式 ignore（`.markdownlint-cli2.yaml` 的 `docs/wiki/**`）并写明理由：逐字复制导出的内容，重跑导入会覆盖任何手改。**这两件事必须分开看**：ignore 是看得见的排除，xargs 切碎是看不见的漏检；只做后者会得到「绿灯但什么都没查」。
- 同一判据还要覆盖 pre-commit：`.pre-commit-config.yaml` 顶层加 `exclude: ^docs/wiki/`。实测 `trim trailing-whitespace` 会改 102 个页面里的 64 个、删掉 646 处行尾空格，其中 **341 处是 Markdown 两空格硬换行**——删掉会把两行合并、直接改变渲染。钩子手改生成物还会被下次导入覆盖，等于每次 `wiki import` 之后都留下一批假 diff，review 时分不清是真变化还是空格。
- 同一类漏洞在 `tests/doc_version_contract.rs` 又出现一次：导入页里 `releases/download/vX.Y.Z`（占位写法）触发 `live_docs_never_hardcode_a_release_version_in_install_links`。那里按既有判据处理——`.qoder` 本来就在 `SKIP_DIRS` 里，理由是导出内容会摘录项目文档，`docs/wiki/` 是同一份内容的逐字副本，于是加 `is_generated_doc()` 跳过，而不是去改生成物。
- 可复用的检查动作：**按文件统计报错数，再与文件总数对账**。这次 84 vs 101 的差值就是全部线索；只看退出码或总错误数永远发现不了「漏检」。

**证据：** 2026-12-13 实测。修前：`./scripts/lint-docs.sh --changed` exit 1、3696 条错误（MD032 2484 / MD022 837 / MD009 250 / MD056 11 / MD038 7 / MD051 3 / MD034 2 / MD031 1）、84 个文件有报错、含空格文件 0 条；`grep -nE " +$" "docs/wiki/API 参考/API 参考.md"` 第 33 行有行尾空格。修后：exit 0，`Finding:` 行含完整带空格路径，`Linting: 4 files`（本轮改的 README / README_zh / docs/COMMANDS / docs/COMMANDS_ZH）`0 issues`。仓库 HEAD 此前 155 个 md 里 0 个含空格，所以这个漏洞此前没有受害者。

**可迁移的部分：** 一道门禁「没报错」和「检查过了」是两件事，而两者的区别通常只在**分母**上：把报错数与应检文件数对一下，漏检就会自己跳出来。另一条：凡是把文件列表交给外部命令的管道，都要问一句「这个命令拿到不存在的路径时会怎样」——`xargs` 切碎 + 工具静默跳过，是最安静的一种失败。

## 2026-12-13 把外部「AI 味检查」从文章里搬成代码守卫：写测试时抓到两处自己造的误报

**现象：** 用户连发多条 X 链接要求「吸收、移植、借鉴、优化完善」。其中 Oil 的纯 AI 视频工作流博客（无开源代码）和 story-studio（CC BY-NC-SA 4.0，与本项目 MIT 不兼容）都提到把「AI 味」写成程序检查。项目里 `suggest.rs` 的「空壳句式」只扫标题，`copy_risk.rs` 只扫广告法词，`ai.rs` 的提示词写着「少用超过 30 字的长句」——那是拉不住模型的软约束。缺一个扫正文、可解释、不硬拦的 AI 腔调守卫。

**根因：** 「关键约束下沉到 runtime」这条原则，在文案质量这一维度上只落实了一半：编造数字有 `suggest` 的出处核对，违规词有 `copy_risk`，但「读起来像批量生成」的判据仍留在提示词里。提示词是软约束，模型可以无视；而这类判据完全可以定义成程序规则（套路句式重复次数、长句占比、数字有无支撑）。

**修复：** 新增 `src/ai_flavor.rs`（`preflight` 里一条独立的 `ai_flavor` warn，与 `copy_risk` 语义分离），三类判据全部 Rust 自写、不搬任何外部代码：① 成对强转折句式（不是…而是…、与其说…不如说…）重复 ≥2 次；② 单行超长句占比 >50%（≥3 句、每句 >40 字才判）；③ 精确数字（小数或四位以上整数）全文无「据/来源/统计」等支撑词。跳过 frontmatter / 代码块 / 行内代码 / 链接目标 / HTML 注释，命中带 `body:L<行>` 出处，一律 warn 不硬拦。

**防复发：** ① 早期版本把「真正的」「重要的不是」也单次计数，写测试时当场发现「真正的答案 / 真正的问题」会误报——删掉高频正常词，只留必须成对出现的模板；② `has_precise_number` 最初用 `split_whitespace`，中文实测写法（`提升了37.6%`）没空格，改成逐字符扫数字串；③ 改完又补版本号用例，测试**当场红了**——`v2.1` / `Python3.11` 被判成精确数字，遂加版本前缀白名单与年份排除。三条都是写测试时抓出来的自己造的缺口，不是事后补的。

**证据：** 独立 worktree（`borrow/copy-quality`，基于 `origin/main` 7f59e4d）实测：`cargo fmt --all -- --check` 通过、`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 无警告、`env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run --all-features` **1791 passed / 1 skipped**（基线 1774，本批新增 17 条）。版本号那条测试先红后绿，是整个改动里唯一一次真实失败——它证明误报缺口确实存在、不是我臆想出来的。主工作区有并发会话的未提交改动，本批全程在 worktree 做，未碰主工作区。

**可迁移的部分：** 借鉴外部项目时，「许可不兼容」不等于「无可吸收之物」——CC BY-NC-SA 的实现不能搬，但它描述的判据可以自己用 Rust 重写。更重要的是：新守卫最容易伤人的地方不是漏报，而是**误报把守卫变成噪音源**（Tech 文章里「真正的」「不是 A 而是 B」都是正常写法）。写守卫时先为「高频正常写法」准备反例测试，比先写正例更能发现判据设计缺陷。

## 2026-12-13 把方案里的「证据链 + 成本护栏」契约落成 Rust 类型：从「没人用的类型」退回每个符号都有生产调用点

**现象：** 承接上一批「吸收移植」的架构方案（`INPUT_PIPELINE_ARCHITECTURE_ZH.md` 第五、六节），把 Stanley 的「每条选题都挂证据链」「调用前先算钱」和 Oil 的「模型照规范填空」落成代码。方案里的 `Evidence` / `TopicCandidate` / `CostGuard` / `TopicReceipt` 在代码里都不存在（`src/evidence.rs` 是发布截图检查，只是名字撞车），而 `radar suggest` 早就做到每个钩子标出处——那是现成蓝本，不是凭空造。

**根因：** 方案的契约若只写成文档约定，或只落类型、不接生产链路，就会变成第二个 `PublishTarget`（有 trait 没人实现）。这类「看起来完成了」的类型比没有更糟：文档说有守卫，实际调用点可以绕过。

**修复：** 新增 `src/radar/topic.rs`，落地精简契约并接进 `suggest.rs`：① `Evidence` 三字段非空才算 grounded；② `TopicCandidate` 必须挂非空证据；③ `Confidence` 元组字段私有，只能由 `from_counts` 从程序计数构造——模型自评的裸分数在类型上进不来；④ `TopicReceipt::from_candidates` 构造时就地执行两道守卫（超预算→零候选、无出处→剔除），不是可跳过的调用点约定。`suggest` 的四类钩子全部经 `grounded_hook` → 回执守卫才进输出，自检行消费 `detail` / `is_ok`。

**防复发：** ① 第一版造了 `FeedbackRecord` / `source_unavailable` 等类型，只有测试在用——`clippy -D warnings` 报 6 个死代码。按纪律不用 `#[allow(dead_code)]` 掩盖，而是砍掉依赖后续环节（发布侧回执 / 抓取侧）的类型，缩到每个符号都有生产调用点的闭环，把推迟项在方案里写明落点。② 超预算守卫接进 `from_candidates` 而非调用点，让「成本未知不产出」在结构上成立。③ 变异验证：把 `Evidence::is_grounded` 改恒真、把回执过滤去掉，两条对应测试都当场变红。

**证据：** 同一 worktree（`borrow/copy-quality`）：`cargo fmt --all -- --check` 通过、`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 无警告、`--no-fail-fast` 全量 **1812 passed / 1 skipped**（本批新增 16 条 topic 测试 + suggest 接线）。一次全量里 `bili::client` 测试偶发失败，单跑即绿，是既有的并行 env flaky，与本批无关。一个必须记住的坑：变异后 `cp` 还原源码，cargo 增量编译仍跑变异后的二进制——`cargo clean -p moonpub` 后测试才恢复绿；变异验证的「还原即恢复」不可信，必须清缓存或改 mtime 强制重编。

**可迁移的部分：** 契约落地要「接线优先」——先找到已有链路（这里是 `suggest` 的出处标注）作为接入口，让新类型被真实调用，再谈扩充。死代码警告是架构信号而非噪音：它精确指出「你造了一个没人用的东西」，正确回应是接进生产或砍掉，不是 `#[allow]`。另外，把守卫放进构造函数（`from_candidates`）而非调用点，是让「忘记调用守卫」在结构上不成立的有效手法，与 `bili` 把 preview/execute 拆两个函数的思路同源。

## 2026-12-13 把「按体裁算中位数」从选题方法论落成 analyze 的判断依据：一个离群爆款就能让均值说反话

**现象：** Stanley 那篇「爆款数据蒸馏系统」四步里的第 2 步是「对标账号按体裁算播放中位数，不看单个爆款」。方案第七节第 3 步写了这句，但 `radar analyze` 当时按单条 `engagement_score()` 排序取 top，本质是「看单条最高分」——一条爆款就能霸榜。

**根因：** 「不看单个爆款」是语义判断；不落到统计口径上，它就只是一句方法论。均值会被离群值拉动：赛道 A=[10,10,10,1000] 均值 257，赛道 B=[100,100,100,100] 均值 100——均值说 A 好；中位数 A=10、B=100——中位数说 B 好。统计量选错，结论正好反过来。

**修复：** 在 `src/radar/analyze.rs` 加 `median_u64`（奇数取正中、偶数取中间两数向下取整平均，空组返回 `None` 而不是 0）与 `track_baselines`（按 keyword 分组取每组互动中位数，按水位降序），接进 `analyze_article` 输出末尾的「赛道水位」段；推荐赛道由中位数决定，并写明「单条爆款不改变这个判断」。

**防复发：** ① 可证伪测试 `track_baseline_contradicts_mean_when_one_outlier_exists` 先断言「按均值会得出相反结论」，再断言输出采用中位数——谁把中位数换回均值，测试当场红（已做变异验证）。② 接线测试 `analyze_output_includes_baseline_section` 用真实临时目录 + `TrendSample::to_json_line()` 走完整 `analyze_article`，防止中位数函数变成没人调的摆设（这一条当场抓到我写错 store 路径：应是 `.moonpub/trends.jsonl`）。③ 空组返回 `None` 而非 0，避免「没样本」被误读成「赛道很冷」。④ 变异后照上一条的教训先 `cargo clean -p moonpub` 再验还原。

**证据：** 同一 worktree（`borrow/copy-quality`）：fmt/clippy 干净；`--no-fail-fast` 全量 **1819 passed / 1 skipped**（本批 +7 条中位数测试）；文档契约 6/6、lint-docs 0 issues。变异验证：把 `median_u64` 改成均值，`median_is_not_dragged_by_one_hit_wonder` 与 `analyze_output_includes_baseline_section` 当场变红，清缓存还原后全绿。

**可迁移的部分：** 方法论落到代码必须指定统计量——「看常态不看爆款」要用中位数而非均值，这是可证伪的口径选择。写反例测试（构造「均值与中位数结论相反」的合成样本）比写正例更能锁住口径：它把「为什么用中位数」变成一条会红的断言，而不是文档里的一句解释。

## 2026-12-13 接字幕源只做上游的下游：字符串索引的相对/绝对错位又被测试抓了一次

**现象：** 方案第 5 步要接字幕源。并发会话已在主工作区加 `src/bili/subtitle.rs`（字幕→带时间戳文稿），但那是未提交的陌生改动，worktree 里没有——不去搬、不重复它。改为做它的**下游**：`src/radar/transcript.rs` 解析 `[mm:ss] 文本` 文稿，取开场窗口内的行，按程序规则（数字/疑问/反差/长度）打分选钩子，每行挂 `Evidence("subtitle", 时间戳, 原文)` 走 `TopicReceipt` 守卫。评论源按方案默认关，注释写明抓 X / 小红书评论踩条款、不得借字幕名义绕过。

**根因：** Stanley 的「扒前 3 秒字幕钩子」若只写进提示词，模型会把中段金句当钩子、也会编造出处。把「开场窗口 + 出处可核对 + 置信度来自规则命中数」下沉成程序规则，才拉得住。

**修复：** `opening_hooks` 只用 `secs <= 3.0` 的行；排序按信息量分降序、同分按时间升序；`Confidence::from_counts(hits, 4)` 只由程序命中数构造；接进 `analyze_article` 仅当正文出现 `[mm:ss]` 行才追加钩子段，普通文章输出字节不变。

**防复发：** ① 可证伪测试 `opening_window_excludes_mid_video_gold`：45 秒那句信息量最大但不在窗口内，断言它进不了候选。② 变异验证两次——去掉窗口过滤 → 3 条测试红；排序改成只按时间 → `higher_signal_line_ranks_first` 红；清缓存还原后全绿。③ 接线测试走完整 `analyze_article`，同时断言无字幕行的普通文章不出现钩子段。④ 写测试当场抓到自己造的索引 bug：`strip_prefix('[')` 后 `find(']')` 返回相对索引，少补了 `[` 的 1 字节偏移，`[1:02:03]` 被读成 3720（应为 3723）、正文还带 `]`——这是继 `ai_flavor` 之后再犯同一类「相对/绝对索引」错，测试先红才暴露。

**证据：** 同一 worktree：`cargo fmt --all -- --check` 与 clippy 干净；`--no-fail-fast` 全量 **1830 passed / 1 skipped**（本批 +11 条）；文档契约 6/6、lint-docs 0 issues、check-invariants 29 条对齐、check-gates 9 道一致。

**可迁移的部分：** 接外部能力时先问「我是上游还是下游」——重复造一个已有的字幕解析器是浪费，做它下游的「结构化提取 + 证据链守卫」才是新增价值。中文字符串里的字节索引几乎必错：`find` 在 `strip_prefix` 之后返回的是相对串的索引，凡切片前都要确认基准串是谁；把「小时:分:秒」这种一眼能验的边界值写进测试（3723 而非 3720），比看代码更容易发现错位。

## 2026-12-13 「证据绑定提交」是句假话：哈希算自工作区，发版闸问的又是脚下这片 checkout

**现象：** `scripts/evidence.sh check` 打的 `FRESH` 同时答错了两个问题。① 在一棵干净且 FRESH 的树上只新增一个不属于任何提交的 `src/zz_untracked_probe.rs`，check 当场翻成 STALE。`evidence.json` 自称记录的是某个 `commit`，而 `source_hash()` 是 `find src -name '*.rs' -type f` 扫工作区——那个 (hash, commit) 对从提交里重算不出来，换台机器 clone 同一提交只会得到另一个值，「可复算的证据」实际上只在那台机器的当前状态下成立。② `release-pr-check.sh` 调的是不带参数的 `evidence.sh check`，读本地 HEAD，于是发版前那道「被发布的源码有没有证据」回答的是「我这个 checkout 有没有证据」：站在 `de9c35c` 上跑 `--pr 353` 得 `FRESH: 1747 测试 / 82.12%`，同一分支 rebase 到 `3de37c7` 后同一条命令变 STALE，差的是 #351 的 `src/radar/**`。这条缺陷当天就已经写在 `docs/RELEASE_CHECKLIST.md` 第 3 步里，还附了正解，但处置是「过闸前先确认本地 base 就是 origin/main」——一句让人自己小心的提醒，不是门禁。

**根因：** 三层。① **绑定对象错位**：证据要证明的是「那批源码被验证过」，源码的身份是提交（内容寻址、跨机器可复算），工作树不是身份，它装着从未落库的东西。② **同一份失真拆在两处**：只把哈希改成算自 `<ref>` 仍然不够——`check` 只能问「当前 checkout 的 `evidence.json`」，那样就成了「本地证据对远端源码」。要切就得两侧同切。③ **恒真分支**：`src/` 里一个 `.rs` 都没有时 `find` 输出为空，两侧都得到空输入的 SHA-256 `e3b0c442…`，相等 → 照样打 FRESH。这与上一轮修的「CHANGELOG 抽不到版本段就静默打 ✓」同族：空清单参与 equality 时，「全部通过」是假的。

**修复：** `source_hash()` 改走 `git ls-tree -r <ref> -- src`，取 blob 行排序后 `shasum -a 256`（blob oid 已是 git 的内容指纹，再取一次哈希只是为了让同一提交在任何机器上复算出同一个值）；不在 git 仓库、ref 解不开、`src` 树里无 `.rs` 一律 exit 3 失败关闭。新增 `check --at <ref>`，两侧同 ref：`evidence.json` 用 `git show <ref>:evidence.json` 落到 `mktemp`（`trap` 清理）。保守方向补回来——不带 `--at` 时用 `git diff --quiet HEAD -- src` 判脏，未提交的**被跟踪** src 改动仍判 STALE（未跟踪文件不再计入）；`record` 的脏树拒绝挪到跑测试之前，工具环加 `git`。`release-pr-check.sh` 1b 先 `git cat-file -e "${head_sha}^{commit}"`（取不到 exit 3，注释写明「不许退回看本地工作区」），再 `evidence.sh check --at "$head_sha"`。

**防复发：** ① `tests/evidence_contract.rs` 的 sandbox 从裸目录改成**真 git 仓库**，并用 `HOME=<tmp>` + `GIT_CONFIG_GLOBAL=/dev/null` + `GIT_CONFIG_NOSYSTEM=1` 中性化全局 `core.hooksPath` 与 `commit.gpgsign`（否则临时目录里 `commit -a` 会被仓库外的钩子和签名配置搅得产不出提交）；测试里另用 Rust 独立复刻一份 `source_hash_at`，作为「另一台机器重算」的第二算分。② 删掉那条自指断言：它原本要求脚本文本里必须出现 `find src -name '*.rs' -type f -print0`，改算法的人同步改掉字面量就永远绿——换成行为断言（只提交版本元数据后 check 仍须 FRESH）。③ 登记 `invariants.toml` id=55（1 guard + 4 also），并实测「把 guard 函数改名 → `#55 守卫符号不在 …` 红，还原 → 绿」。④ 已知缺陷入档必须三选一（机器门禁 / 显式接受 + 理由 / 待办 + 触发条件）：本轮正是上一条纪律的兑付——同一件事在文档里躺了几天靠人自觉，直到配上「本地树新鲜而 PR head 过期」那条红场景才算被挡住。⑤ rebase 会改写分支内提交，所以文档里的 sha 只能指 main 上的稳定提交或本轮最终树上的提交：本轮先写下 radar 修复那条提交（当时叫 `9df370d`，rebase 后变成 `2ad5497`，旧 sha 立刻成了只有本地 reflog 才解得开的悬空引用；**这条纪律写下之后不到一小时又被兑现了一次**——PR #366 rebase 到 `df90d7e` 之后，那两个 sha 自己也死了，所以本轮最终把文档里的分支内 sha 全换成「PR 号 + 提交标题」）——同一条纪律也适用于 `--amend`，`7e228ef` 就是这样被自己 amend 掉的。判据：`git merge-base --is-ancestor <sha> origin/main || git merge-base --is-ancestor <sha> HEAD`，两条都不成立就是死引用。按这条判据扫本轮新增的行：**当作证据锚点的死引用已经清零**（原先那处 `a042da1` 换成「PR 里那条提交的标题」），本段为了说明规则而点名的 `9df370d` / `7e228ef` / `a042da1` 是反例本身，不是可复算的引用；另外 PROGRESS、本文与 RELEASE_CHECKLIST 里还留着 7 个更早轮次写下的死引用（`652923a` `7439bdc` `9539021` `db4d47e` `ec0f2d4` `4aa3445` `7518cf6`），它们出现在被改写的历史语境里，改不改是另一个决定，本轮没有悄悄扩大范围。 ⑥**「相对 main 的改动行」在分支落后时是反向 diff**：本轮 main 前进了三次（#364 / #367 / #368 / #370 / #371），第二次 rebase 之后我没重新 fetch 就跑 `./scripts/mutants.sh`，它把「我的分支还没有 main 新代码」算成删除行——`git diff -U0 origin/main..HEAD -- src` 一下变成 67 个 hunk、45 个不在 `mod tests {` 里，于是报出 `抓住 26 / 存活 0 / rc=0` 的**假绿灯**：它测的根本不是本轮改动，而是别人的新代码在缺少我这边的版本时会不会被改坏。判据两条：跑这类工具前先 `git fetch`，再确认 `git merge-base origin/main HEAD` 等于 `origin/main`；不相等就说明分支落后，diff 形状不可信，先 rebase 再测。

**证据：** 本机实测（工作树 `fix/evidence-commit-bound`，base `7f59e4d`）。清单一致性：`find src -name '*.rs' -type f` 得 110 个，`git ls-tree -r HEAD -- src` 的 blob 行也是 110 个（rebase 到 v0.4.53 之后同一实验是 113 == 113，差的 3 个是 main 新增的模块），`comm` 两个方向差集皆空——换算法没有悄悄改变覆盖范围。提交的纯函数性：新哈希 `c3f530679431e69745da96bc656d96d9827b8f77b61f8be038127d540fa159aa`（当时分支基点 `7f59e4d` 的 src 树——第一批改动只落在 `scripts/` 与 `tests/`，src 没动，所以基点与它算同一个值；那批改动在 PR 里的标题是 `fix(gates): bind verification evidence to the commit, not the checkout`（分支内 sha 不写死，理由见防复发 ⑤）。第二批 radar 测试改动后是 `bc95aeeea5bd578e…`，rebase 之后是 `9d9054fbd88a0a79…`，最终含 mock 修复的重录是 `deaccdf4eb7a12f8…`）在同一条判据下各跑过一次四状态实验，三次都是四状态全等。原文记录的那次实验在「干净树 / 加未跟踪 `.rs` / 只 `git add` 不 commit / 还原」四种磁盘状态下四次读数全等；改一个被跟踪的 `src/help.rs` 不提交 → `rc=1` 且消息点名 STALE。门禁：`bash -n` 通过；`release-pr-check.sh --selftest` 仍 10 场景全绿；`nextest --test evidence_contract` 13/13；全量 `cargo nextest run --all-features --no-fail-fast` → 1780 passed / 1 skipped / rc=0（以上是第一批那棵树的数字；补上 flake 修复与 `record` 两条守卫后是 15/15 与 1783 passed / 1 skipped，rebase 到 v0.4.53 后最终是 15/15 与 1840 passed / 1 skipped，见下一条）；clippy `--all-targets --all-features --tests --benches -- -D warnings` 干净；`taplo fmt --check` 通过且 `git diff --numstat invariants.toml` 是 `14 / 0`（纯追加，HEAD 的 264 行逐字仍在且顺序不变）。真实 PR：`./scripts/release-pr-check.sh --pr 359` → `STALE: 8196f5781779… 的源码已变` + `FAIL: PR head 8196f578… 的源码没有对应的验证证据`，rc=1（换算法导致全仓证据需重录，是预期中间态；重录已在 rebase 后的同一棵干净树上做完——`record` rc=0，`9d9054fbd88a0a79…` / 1840 测试 / 行覆盖 82.74%，`check` 转 FRESH；顺带量出换算法的代价：`check --at origin/main` 报 STALE，main 那份 `78145309…` 是旧算法算的工作区哈希，而 `a63f891` 的 src 树在新算法下是 `191f5b9e…`）。**四条变异 + 一条暴露的真实空洞**：M1（空清单守卫改恒假）只红 `a_source_tree_without_rust_fails_closed`；M2（`src_dirty` 改恒不脏）只红 `stale_source_makes_the_evidence_fail` 与 `record_refuses_a_dirty_source_tree_before_running_tests`；M3（把 `EV="$TMP_EV"` 换成 `:`）**在旧测试集上全绿**——这不是假存活而是测试空洞，因为 `git show "$AT:evidence.json"` 失败会先命中「ref 里没有证据」那道守卫，于是「读的是哪一份 evidence.json」从来没被钉住；补 `check_at_reads_that_refs_own_evidence_file`（让 good ref 自带对得上的证据、本地 HEAD 的证据写成 64 个 `0`，只有两侧同 ref 才可能 FRESH）之后 M3 精确红这 1 条；M4（哈希退回扫工作区、但用 `git hash-object` 保持 oid 口径一致）红 3 条，而我首轮预测 2 条，漏的是 `check_at_reads_that_refs_own_evidence_file`——预测不全原样记在变异脚本注释里，不事后改写成「本来就该这样」。变异脚本自己也有两个先失败后修好的坑：测试名解析没剥掉 `( 8/12)` 前缀，导致隔离正确的 M1/M2 被误报 BAD；M4 第一版用 `shasum -a 256 "$1" | cut -c1-40` 造假 oid，等于同时换掉哈希公式，结果 8 个测试全红，改用 `git hash-object` 才只留下「来源是工作区」这一个变量。同轮还查出一个**与本轮改动无关**的全量测试 flake（`add_trend_sample_stamps_the_current_wall_clock`，四次全量红了两次）：起初我按「未复现、根因未定」记了一句就放过了，继续往下查才发现根因是测试临时目录名只到 pid + 序号、而 macOS 会重用 pid——完整取证与修复见同日「临时目录名只到 pid + 序号」那条。教训是：**「没复现到」不等于「根因未定」是可以交差的结论**，它挡住的是 record，值得当场查到底。

**可迁移的部分：** 任何「绑定到 X」的说法都要先问一句：从 X 出发，能不能在没有我这片工作区的机器上重算出同一个值？答不出来就说明它没绑定自己声称的东西。第二条同族：凡是「拿一份清单算指纹再做 equality」的检查，都必须单独处理清单为空的情况——空清单参与比较时 `hash(∅) == hash(∅)` 恒真，而它的输出和「全都对上了」一模一样。第三条方法学：变异全绿要分两种读法，被改变的那行为若被上游另一道守卫先短路，全绿就是测试空洞而不是等价变异；区分方法是造一个「只有被测那条能区分」的场景（这里让两份 evidence.json 都对得上不同的 ref），而不是接受「反正有别的守卫会红」。

## 2026-12-13 临时目录名只到 pid + 序号：macOS 重用 pid 后，append 把五小时前的样本喂给了下一次运行

**现象：** `cargo nextest run --all-features` 在四次全量运行里红了两次，都红同一句断言：`radar::store::tests::add_trend_sample_stamps_the_current_wall_clock` 报「补盖的时间戳必须落在写入前后两次读钟之间」。但它单独跑绿、跑 `test(radar::)` 163 个全绿、`--no-fail-fast` 重跑也全绿——看起来就是一个高负载下的时间 flake。第二次红恰好把 `./scripts/evidence.sh record` 挡在第一步（rc=100）。

**根因：** 不是时钟，是**目录复用**。`src/radar/store.rs` 的测试 helper `unique_dir` 把路径拼成 `moonpub-radar-<tag>-<std::process::id()>-<seq>`：`seq` 是进程内原子计数，每个 nextest 子进程都从 0 开始，于是名字的唯一性实际只由 pid 提供。而 macOS 会重用 pid，测试又从不删自己的临时目录（当天 `$TMPDIR` 里堆了 2760 个 `moonpub-radar-*`），`add_trend_sample` 写的是 `.moonpub/trends.jsonl` 且是 **append**。取证：`moonpub-radar-wall-clock-10398-0/.moonpub/trends.jsonl` 里有两行，`captured_at` 分别是 1797144249（14:44:09）与 1797161860（19:37:40）——相隔五小时的两个进程拿到了同一个 pid。后一次运行的 `got[0]` 读到的是**上一轮**那行样本，它的 `captured_at` 自然早于本次的 `before`，断言必红。生产代码没错，错在测试脚手架把「跨运行唯一」当成了前提。

**修复：** ① 新增 `fresh_temp_dir()`：`remove_dir_all` → `create_dir_all`，`unique_dir` 改走它；`src/radar/velocity.rs::temp_root` 同样加一次清理（它喂的也是 `add_trend_sample`）。删同名目录是安全的：并发进程之间 pid 必然不同，`seq` 只用来区分同一个进程里的不同用例。`src/radar/store.rs::write_lines` 不改——它用 `fs::write` 整份覆盖，本来就不累积。② 新测试 `fresh_temp_dir_clears_a_surviving_directory_with_the_same_name`：先在同一目录里播一行旧样本，再让同一个路径重新过一遍清理逻辑，断言读回来是空的——这正是 pid 重用那天的场景。③ 把 `add_trend_sample_stamps_the_current_wall_clock` 补上 `assert_eq!(got.len(), 1, "临时目录里只能有本次写入的一行")`，万一将来还有别的跨运行污染，报出来的是「目录不干净」而不是那句误导人的时间戳不等式。

**防复发：** 任何用 `pid` 参与命名的测试临时目录，都必须**先清后建**，或者干脆交给真正唯一的 token（nanos + 原子计数、`tempfile` 之类）。判据是一句话：这个目录名有没有可能在**下一次运行**里再次出现？只要答案是「可能」，而写入是 append，就已经埋好一个只在特定日子复现的 flake。同理，断言 `got[0]` 之前要先断言 `got.len()`，否则读到的是谁的样本都不知道。

**证据：** 2026-12-13 本机实测。残留目录计数：`tempfile.gettempdir()` 下 `moonpub-radar-*` 共 2760 个；逐行统计 `trends.jsonl` 后命中 `moonpub-radar-wall-clock-10398-0` 有 2 行，两行 `captured_at` = 1797144249 / 1797161860（差 17611 秒 ≈ 4.9 小时），文件 mtime 19:37:40 与那次失败的 nextest 运行对得上。修复后 `cargo nextest run --all-features --test evidence_contract` 15/15 绿、新测试单独跑绿。顺带在同一个坑上补了 `evidence.sh record` 的两处可诊断性修复（见同日上一条与其守卫 id=56）：这次调查之所以绕，一半原因是 record 失败时什么都不打。

**可迁移的部分：** 一个「偶尔红」的测试，先问它读的东西有没有可能来自上一轮运行，再怀疑机器负载或时钟。诊断动作很便宜：把临时目录当成日志读——`ls $TMPDIR` 数一数残留、`wc -l` 看看本该只有一行的文件有几行，比给断言加 `sleep` 或重试有用得多。凡是「名字里只有 pid」+「写入是 append」+「运行完不删目录」三者同时成立的测试，都已经是这个缺陷，只是还没等到 pid 转回来。

## 2026-12-13 mock HTTP 服务只 `read` 一次就回话，RST 把刚写进去的响应一起吃掉（`record` 第二次被 flake 挡住，这次 30 秒就定位了）

**现象：** rebase 到 v0.4.53 之后重录证据，`./scripts/evidence.sh record` 在全量测试 `(169/1840)` 处红：`bili::client::tests::write_requests_are_never_retried_on_a_risk_code` panic `HTTP 200 就该回 body: cannot read response body from http://127.0.0.1:64675/x/vu/web/add/v3: Invalid argument (os error 22)`。同一棵源码树九分钟前刚测过 1840 全绿；把那条测试单独跑十次，红一次。值得记一笔的是**这次定位只花了几十秒**：上一轮 `record` 失败只会留下一行 `== 1/3 全量测试 ==` 和 rc=100，而补上「先接住、再打印」之后，失败输出直接把测试名和断言消息打在屏幕上。

**根因：** `src/bili/client.rs` 的三个 mock helper（`mock` / `mock_recording` / `mock_counting`）都写成 `let mut sink = [0_u8; 4096]; let _ = stream.read(&mut sink);`——读一次就当收到完整请求，然后写响应、出作用域关连接。一次 `read` 只保证拿到内核当前有的那一段：loopback 上 header 与 body 通常合在一个 segment 里，但机器高负载时（当时另有会话在跑 `cargo mutants`，load avg 39）会分成两段。服务端读完第一段（只有 header）就 `write_all(response)` 并 `close`，随后到达的 body 落在一个已关闭的 socket 上，内核回 **RST 而不是 FIN**，而 RST 会丢弃客户端**尚未被读走**的接收队列——「服务端明明写了 200」在客户端就成了 `Invalid argument (os error 22)` / `Connection reset by peer`。生产代码没问题，是测试脚手架自己造出来的时序。

**修复：** ① 新增 `read_request()`：读到 `\r\n\r\n` 为止，再按 `Content-Length` 承诺的字节数收完，`set_read_timeout(500ms)` 兜底。**不等 EOF**——keep-alive 客户端不会关写入方向，等 EOF 就是死等；超时则返回已收到的部分，让上层那句「期望请求 {path}」的断言去报可懂的错。三个 mock 统一改走它。② `content_length()` 单独补一条纯函数测试：它的第一个版本把冒号后的空格当数字开头，`Content-Length: 7` 读成 `None` → 需要的 body 长度算成 0 → 退化成「拿到 header 就走」，分段测试依旧 5/5 红。只看行为测试会误判成「修复没生效」，纯函数先钉住这一层就分得清是解析错还是流程错。

**防复发：** 手写 mock server 的判据只有一句：**`read` 一次不等于「收到一个请求」**。凡是「服务端读完就关、客户端可能还在发」的形状都可能触发 RST，要么把请求读完整，要么在关闭前把已到达的字节排空。任何会带 body 的 mock 都必须配一条手工分段发送的测试；同理，任何只 `read` 一次就应答的本地 HTTP stub，在 CI 高负载批次里都是待爆的 flake。

**证据：** 2026-12-13 本机实测。新测试 `mock_answers_a_request_that_arrives_in_two_segments`（手工分两段写 header / body，中间 sleep 120ms 让 mock 先读到 header，写完 body 再 sleep 150ms 给 RST 一个来回）：修复前 **5/5 红**，报 `分段到达的请求该有的响应: Os { code: 54, kind: ConnectionReset }`；`content_length` 写错那一版仍 **5/5 红**；改对后 **5/5 绿**。原先偶发的那条 `write_requests_are_never_retried_on_a_risk_code` 连跑 **15/15 绿**，`cargo nextest run --all-features -E 'test(bili::)'` **108/108**，`cargo fmt` / clippy（`--all-targets --all-features --tests --benches -D warnings`）干净。顺带记一个 macOS 细节：连接已被 RST 之后，`set_read_timeout` 自己就会返回 `os error 22`——所以那句 `Cannot read response body … Invalid argument` 未必来自 `read`。测试第一版把 `set_read_timeout` 写在两次 sleep 之后，红的是「设超时失败」而不是「读不到响应」，等于给自己造了个假信号；挪到 `connect` 之后立刻调用，报错才落回真正的读取路径。

**可迁移的部分：** 「本地 mock + 客户端」这类测试里出现 `Connection reset by peer` / `os error 22`，先怀疑服务端在客户端发完之前就关了连接，而不是怀疑网络、负载或超时。便宜的诊断动作：把 mock 的读改成「读到 header 结束 + 收满 Content-Length」，再写一条手工分段的测试——它能稳定复现，就不必再等高负载那天。这一条和同日「临时目录名只到 pid + 序号」是同族缺陷的两种形态：**测试脚手架的隐含前提（目录名跨运行唯一 / 一次 read 等于一个完整请求）不成立时，红的位置和真正的原因隔着一整个协议栈**。

## 2026-12-13 合规包不记源内容：源改过之后旧包照样能发

**现象：** 返工时换了一张图、改了一句图注，`moonpub xhs-publish <旧包>` 的预检依旧全绿、依旧能发。`compliance.json` 里的 `overall_passed=true` 看上去像「这份内容合规」，实际它只对打包那一刻的源成立，而包里没有任何东西记录「源是什么」。

**根因：** 打包只把 `source_archive`（路径）和 `source_image_count`（张数）写进 `compliance.json`，不记内容；预检读的是包内 `note-*/images/*.jpg`（已转码），与源目录完全解耦。路径没变、张数没变而内容变了（重新压缩、换图、改图注）时，两条线索都看不出来 —— 记路径不等于记内容。

**修复：** 新增 `xhs_package::source_fingerprint`（长度前缀 + blake3，覆盖 `--article` 指定的 md 与 `assets/` 每张图的文件名 / 字节数 / 内容；长度前缀是为了避免 `("ab","c")` 与 `("a","bc")` 算出同一个哈希）。打包与复核共用同一份 `collect_sources`，不在两处各写一套过滤规则。`compliance.json` 加 `source_article` / `source_fingerprint`；`plan_package` 开头发起复核：指纹不符硬拦并打印新旧指纹，复核不了（源目录已删、旧包没记指纹）只警告放行，警告进 `XhsReport.warnings` 并在文本报告里逐条打印 —— 只放在 `--json` 里等于静默。

**防复发：** 三条测试：`source_fingerprint_changes_only_when_the_source_changes`、`plan_package_rejects_a_package_whose_source_changed_after_packaging`、`plan_package_warns_when_the_source_cannot_be_rechecked`（删 assets / 删 `source_fingerprint` 两种复核不了的情形都必须留下警告）。受控变异（把指纹比较改成永假）→ 拒绝测试变红，还原后全绿。

**证据：** 2026-12-13 真机 dry run 四条路径：源未变 → 预检通过无警告；源图追加 1 字节 → `源内容在打包之后变过（…）：指纹 a1f134e4… → 931d850a…`；源目录删掉 → `⚠ 无法复核源指纹（找不到 assets 目录…），按原包继续发布`；旧包 `output/20220131-chuxi/xhs-final`（无 `source_fingerprint`）→ `⚠ compliance.json 没有 source_fingerprint（旧版本打的包）`。`cargo nextest run --all-features` → **1676 passed / 1 skipped**（本分支提交树的干净 worktree；含另一会话未提交改动的混合树为 1677 passed / 1 skipped）；fmt / 严格 Clippy 全清。

**可迁移的部分：** 「校验通过」与「被校验的对象没变过」是两件事。硬拦与软警告的分界是能不能复核：能复核就必须拦，复核不了只能警告 —— 但警告必须出现在人看得见的地方，否则守卫等于悄悄失效。

## 2026-12-13 全量 lint 恒红 964 个错误，而 CI 只跑 --changed

**现象：** `./scripts/lint-docs.sh`（全量）在本机恒红，报 964 个错误；`./scripts/lint-docs.sh --changed` 是绿的。CI 里只有后者（`.github/workflows/build.yml:78`），所以全量这条门禁从来没被真正执行过，红了很久也没人知道。

**根因：** 两处覆盖缺口。其一，markdownlint-cli2 的 `globs: **/*.md` 不认 `.gitignore`，把 `output/`（83）、`ready/`（33）、`.workbuddy/memory/`（848）一起扫进来 —— 全是生成物与本机缓存，没有一个来自仓库文档。其二，`--changed` 只用 `git diff --diff-filter=AM`，未跟踪的新 Markdown 完全不在列表里：刚写完还没 `git add` 的 operations 记录一次 lint 都没跑过，而那正是最容易带着格式问题进提交的一批文档。

**修复：** `--changed` 增列未跟踪文件，并排除隐藏目录（`.qoder/` 等工具缓存天然出局，已跟踪的 `.github/PULL_REQUEST_TEMPLATE.md` 不受影响）。全量模式改为「已跟踪 + 未跟踪且未被 `.gitignore` 忽略」再喂给 `--no-globs` —— 跟随 `.gitignore` 而不是再维护一份忽略清单。`.markdownlint-cli2.yaml` 只补两条真正的生成物：`.qoder` 与 `writing/photos-2026-select`（它的 `#夜拍 #星空` 是小红书话题行、不是标题，按手写文档规则卡只会得到假阳性）。

**防复发：** 全量 → 154 文件 0 issues；`--changed` → 5 文件 0 issues，其中包含本轮新写、当时还未跟踪的 operations 记录。脚本注释写明为什么不能用 markdownlint 自带 glob，避免下次有人「简化」回去。

**证据：** 2026-12-13 实测：修复前全量 964 个错误（`.workbuddy` 848 / `output` 83 / `ready` 33），修复后 0；`--changed` 修复前不含未跟踪文件、修复后包含。

**可迁移的部分：** 「门禁在 CI 里跑」不等于「门禁会红」。修门禁前先问两句：它现在报的错误该不该由它管？它没报的那部分是不是本来就该报？—— 一个恒红到没人看的门禁，比没有门禁更糟。

**复现（2026-12-14）：** `typos` 是同一族的另一种形态，而且更安静：`.github/workflows/**` 里一个 `typos` 都没出现（实测 grep 零命中），它只挂在 `just check` 与 pre-commit 上。main 合进 `docs/wiki/`（102 个 `moonpub wiki import` 的生成物）之后，任何人本地跑 `just check` 都会撞上 11 处红（mermaid 节点 id `THM` / `STRAT` / `OT`），而 CI 一路绿——「本地门禁红、CI 绿」这个组合本身就是「两边判据不一致」的证据，而不是「我机器的问题」。修法不是把 `typos` 摘出 check 链，也不是手改生成物（下次 `moonpub wiki import` 整体覆盖），而是把 `.markdownlint-cli2.yaml` 已有的「`docs/wiki/**` 是生成物」这条边界抄进 `_typos.toml` 的 `[files] extend-exclude`：两道文档门禁对「什么是生成物」必须给同一个答案。

## 2026-12-13 B 站图文动态原样上传字节，把拍摄地点一起交给了平台

**现象：** `moonpub bili images --execute` 把 `std::fs::read` 拿到的字节原样塞进 multipart 上传，不检查也不剥离 EXIF/GPS。实测除夕那批华为原图（`output/20220131-chuxi/src/*.jpg` 与 `src-crop/`）的 EXIF 里有 GPS 纬度、经度、海拔和 GPS 时间戳，机型 HUAWEI CDY-AN90。同一批照片走小红书是安全的（重新编码天然剥离，`compliance.json` 里 `all_exif_gps_stripped = true`），走 B 站原图则会把「那顿饭拍在哪」一起传上 B 站 CDN。

**根因：** 图文动态的 `check_image` 只校验「metadata 可读 + 是文件 + 扩展名在白名单」，格式判据跟扩展名走，上传路径没有任何元数据处理。而同一模块的 `publish.rs::cover_mime` 按魔数判格式，注释里明写「声明成 image/jpeg 却塞 PNG 字节，B 站要么拒、要么存下一张坏图」—— 同一条链路里两套判据，谁都没觉得该统一。另一层原因是小红书那条链路把「剥离」做成了重编码的副产品，B 站这条走接口直传，根本没有那一步。

**修复：** 新增 `src/media_meta.rs`（底座，登记进 `tests/module_boundaries.rs` 的 `LEAVES`）：`sniff_format` 按魔数认格式，`scan` 一次扫描同时给出「有哪些元数据段」和「剥离后的字节」，`has_metadata` 在结构读不懂时返回 true（故障关闭）。图文动态改为 `inspect_image`：字节与扩展名不一致就报错，结构读不懂就硬拦；`upload_image` 上传剥离后的字节、MIME 跟字节走；`render_plan` 逐张报出 `carries APP1/Exif …` 或 `no EXIF/GPS`。`cover_mime` 与 `xhs_package::jpeg_has_exif` 都改为委托 `media_meta`，三处判据收成一份。

**防复发：** 剥离是段级的而不是重编码：只丢 COM 与 APP1–APP15 里除 APP2（ICC，丢了会偏色）/ APP14（Adobe，影响 YCbCr / CMYK 解释）之外的段，图像数据一个字节不动，所以画质不变；华为原图在 APP7–APP10 藏的私有段也一并丢。检测与剥离来自同一次扫描，不会出现「检测说干净、剥离却没处理」。红线写进 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的 B 站小节，`bili->media_meta` 登记为 `module_boundaries` 的已知依赖边。

**证据：** 2026-12-13 实测：真机预演（默认 DRY RUN，未发任何请求）输出 `1. …/IMG_20220131_172540.jpg — JPEG, carries APP1/Exif / APPn / APPn / APPn / APPn (3899030 → 3678071 bytes once stripped; stripping happens before upload)`；临时单测（跑完即删）对同一张真实原图验证剥离后仍可解码，3456×4608，像素逐字节一致；`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清，`cargo nextest run --all-features` 全绿。

**可迁移的部分：** 「这批图能不能原样传上去」要在**上传前**问，而不是等出事再问。隐私剥离和格式判据都应该是底座能力，不该由每条发布链各自实现 —— 各自实现就会长出两套判据，而两套判据迟早分叉。

## 2026-12-13 对没查过的格式说「干净」，等于替一张没看过的图做担保

**现象：** `media_meta` 落地后，预演输出里 GIF 会打 `no EXIF/GPS`。而 GIF 压根没被扫描：`scan` 对它只做 `stripped.extend_from_slice(bytes)`，不解析任何块结构。`markers` 为空在这里的意思是「没查」，不是「查过且干净」；`upload_image` 里的剥离后复验 `has_metadata(&scan.stripped)` 也照样对 GIF 下结论。

**根因：** 把「没发现」当成了「不存在」。`markers` 是一个空集合，两种语义塞进了同一个值里，调用方只能看见集合空不空，于是必然把两种情况说成同一句话。

**修复：** `Scan` 加 `inspected: bool`（JPEG / PNG 为真，GIF 为假）—— 凭据放进数据里，而不是留在注释里靠人记。`render_plan` 改三分支：没查过的说 `metadata not inspected (GIF carries no standard EXIF/GPS segment; uploaded unchanged)`，查过且干净才说 `no EXIF/GPS`，带元数据说 `carries …`。`upload_image` 的复验加 `scan.inspected &&` 前置：对没看过的图复验，等于对没看的东西下结论。负向边界测试 `a_gif_is_reported_as_not_inspected_rather_than_clean` 钉住这条，登记为 `invariants.toml` id 28（同批还有 id 26「预演必须报出 EXIF 且上传前剥离」、id 27「结构读不懂必须硬拦」）。

**防复发：** 三条守卫都在 `just check` 的 test 依赖链上。以后再加「不解析结构」的格式，`inspected` 必须为假，否则这条测试会红。`xhs_package` 侧不受影响：打包产物恒为 JPEG（`transcode` 用 `JpegEncoder` 重编码），不会碰到没查过的格式。

**证据：** 2026-12-13 实测：`./scripts/check-invariants.sh` → `不变量守卫对齐：28 条（auto 27 / manual 1，上限 2）`；`./scripts/lint-docs.sh --changed` → 0 issues；`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清；`cargo nextest run --all-features` → 1704 passed / 1 skipped（其中 `media_meta` 22 条）。未做真实发布：`--execute` 从未运行，B 站侧仍需 `BILI_COOKIE` 才能真发。

**可迁移的部分：** 「没发现」和「不存在」是两个结论，代码里必须有一个字段把它们分开。只靠注释提醒，迟早有人只看集合空不空就开口。

## 2026-12-13 变异测试里的三类噪音：假等价变异、死循环变异、静默失效的 exclude

**现象：** 给 `media_meta` 跑变异测试（`./scripts/mutants.sh --lib --module media_meta --jobs 1`）连跑三轮，每轮的「存活」都不是同一类东西：

1. 第一轮 97 个变异体：24 存活 / 70 抓住 / 2 无法变异 / 1 超时（27 分钟）。24 个全在 `scan_jpeg` / `scan_png` 的未覆盖分支上——真缺口。
2. 补完 11 条测试后重跑，冒出新的超时与存活，其中两条让扫描原地打转，被迫中断。
3. 修完写法跑完 84 个变异体：81 抓住 / 1 存活 / 2 无法变异。剩下那条 `bytes[i + 1]` → `bytes[i * 1]` 看着也是等价变异。
4. 补一条 70 KB 块的测试后再跑 84 个：82 抓住 / 0 存活 / 0 超时 / 2 无法变异（17 分钟）。

**根因：** 三类噪音各有出处。

- **等价变异是写法养出来的。** 手推的填充循环 `while bytes[j] == 0xFF { j += 1 }`：`+`→`*` 在 `bytes[i] == 0xFF` 已被断言拦过之后行为完全相同（等价），`+=`→`*=` 则原地打转（死循环）。同一行同时养出两类噪音。
- **exclude 会静默失效。** `"media_meta.rs:270:18: replace [<] with [<=] in scan_png"` 从写下那天起就没生效过：`[<=]` 在正则里是字符类，匹配 `<` 或 `=`，永远匹配不上 `replace < with <=` 这个名字。失配不报错，变异体照样被跑出来。
- **行号会漂。** 给 `Scan` 临时加一行 `#[derive(Debug)]`，`164:23` 就变成 `165:23`，exclude 当场失效。
- **「等价」可能只是夹具等价。** 那条存活的 `bytes[i + 1]` → `bytes[i * 1]` 在所有夹具上都等价：PNG 块长度全都小于 256，长度字段前两个字节都是 0。而真实照片的 IDAT 动辄几十万字节。

**修复：**

- 手推循环改成声明式的 `find`：`(i..bytes.len()).find(|&k| bytes[k] != 0xFF)`。没有可漂移的推进量，等价变异和死循环变异一起消失。
- 推进量可能被写错的地方，给循环一个与输入长度挂钩的上限：`for _ in 0..=bytes.len()`。每轮至少前进 1，所以上限对合法图永远够用；推进量算错也只会多转几圈然后报错，而不是把整个 nextest 挂到 120s 超时——**超时救不回被别的测试挂住的进程**，`scanning_always_terminates` 那条「线程 + 10 秒超时」的测试拦不住它。
- `scan_png` 里 `if i < bytes.len()` 改写成 `if i != bytes.len()`（i 恒 ≤ len，两者等价）：算子只生成 `!=`→`==`，而那个会被 `bytes_after_iend_are_kept_untouched` 抓住，那条 exclude 直接删掉。
- 补 `a_chunk_longer_than_64k_is_measured_by_its_real_length`：插一个 70 KB 的 `tEXt` 块，断言剥掉后正好回到原图。
- `.cargo/mutants.toml` 顶部写清：改完 src 对应文件后先跑 `cargo mutants --list --file <文件>` 复核行号（`--list` 会应用 exclude，列表里看不到某条才算排掉）。

**防复发：** 三轮下来 `media_meta` 从 24 存活收敛到 0；`.cargo/mutants.toml` 现在只剩 3 条 exclude（`copy_risk` 1 条 + `jpeg_segment_label` 2 条），每条都带行号和「为什么不能连着排掉别的」。变异测试本身不在 `just check` 里（太慢），改了核心逻辑按 AGENTS.md 手动跑一次。

**证据：** 2026-12-13 实测：`cargo mutants --list --file src/media_meta.rs` → 84 个（exclude 生效后）；三轮 `scripts/mutants.sh --lib --module media_meta --jobs 1` 分别为 `97 tested in 27m: 24 missed, 70 caught, 2 unviable, 1 timeouts`、`84 tested: 81 caught, 1 missed, 2 unviable`、`84 mutants tested in 17m: 82 caught, 2 unviable`（脚本退出码 0）；`cargo nextest run --all-features` → 1704 passed / 1 skipped；`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 零警告。脚本按 80 秒/个估出 112 分钟、实际 17 分钟——估错不影响结论，但会让人不敢跑。同一轮 `./scripts/mutants.sh --lib --module bili/image_post --jobs 1` → `25 mutants tested in 4m: 23 caught, 2 unviable`（0 存活 / 0 超时，脚本退出码 0）。

**可迁移的部分：** 看到「等价变异」先问一句：它是对**代码**等价，还是只对**夹具**等价？夹具太小会让一堆真缺口伪装成等价变异。exclude 写完要验证一次（`--list` 里少一条才算生效），因为失配不报错。死循环变异别靠「加个超时测试」兜，要靠写法让循环有界。

## 2026-12-13 标题里的斜杠是路径分隔符：`new "../x"` 写到 drafts 之外还报 `created`

**现象：** 两个都能用真实二进制复现的失败，入口都是最普通的那条命令。`moonpub --articles <tmp> new "a/b"` 直接报错 `.../Articles/drafts/a/b.md: No such file or directory (os error 2)`——它试图写进一个没人创建过的子目录。更糟的是 `moonpub --articles <tmp> new "../escaped"` **退出码 0，打印 `created`**，而文件实际落在 `Articles/escaped.md`（drafts 之外），`next:` 那行给的还是 `Articles/drafts/../escaped.md`。标题是 `join_free_text` 收的任意文本，所以这不是恶意输入才会碰到：随手写个 `new 3/4 法则`、`write 聊聊 a/b 的区别` 就中。`quote` 早就知道这件事——它宁可用 `slugify_shared` 绕开，也不敢复用这条路径，注释里写着「reusing `draft_article_path` here would let punctuation in the quote become part of a path」；知道的人绕开了，不知道的人照样踩。

**根因：** `draft_article_output_path` 只做「空白→连字符」一件事，`/` `\` `:` `*` `?` `"` `<` `>` `|` 与控制字符全部原样留在文件名里。分隔符一旦留在里面，`Path::join` 就把它当目录层级：往上是穿越，往下是写进不存在的目录。同一层还有三个问题：`:` `?` `*` `"` `<` `>` `|` 在 Windows 上会让 `fs::write` 直接失败；控制字符会在 shell 里断行；只由控制字符组成的标题清洗完是空的，会拼出隐藏文件 `drafts/.md`。

**修复：** 新增 `sanitize_title_char`：路径分隔符与 Windows 保留字符逐个换成全角（`/`→`／`、`\`→`＼`、`:`→`：`、`*`→`＊`、`?`→`？`、`"`→`＂`、`<`→`＜`、`>`→`＞`、`|`→`｜`），控制字符直接丢，清洗完为空则兜底成 `untitled`。全角斜杠不是路径分隔符，所以「穿越出去」和「写到不存在的子目录」一并消失。**换成全角而不是删掉**：`3/4` 变成 `3／4` 仍然读得出来，删掉会变成 `34`。做法借自 cobalt `api/src/processing/create-filename.js` 的 `sanitizeString`（AGPL-3.0，只借鉴思路、本仓库独立实现，未搬运任何代码）。保留大小写与中文——`new <title>` 保留大小写是 release smoke 钉住的契约，改成 `slugify_shared` 会让 Windows / Linux / macOS 三边对不上同一篇文章。

**防复发：** 三条测试各钉一面：`title_separators_stay_inside_the_filename`（`a/b` 与 `../x` 都必须落在 drafts 内，且 `Articles/x.md` 不存在）、`reserved_and_control_characters_never_reach_the_filename`（逐个断言九个保留字符没漏进文件名，控制字符被丢，空标题不拼出 `.md`）、`sanitising_keeps_case_chinese_and_hyphenation`（清洗不能伤到已有命名契约）。`write` / `expand` / `polish` 走的是同一个函数，一处修全链路受益。

**证据：** 2026-12-13 实测，真实二进制前后对照：修复前 `new "../escaped"` → `created` + 文件在 `Articles/escaped.md`；修复后 → `created` + 文件在 `Articles/drafts/..／escaped.md`。`new "a/b"` 修复前 `No such file or directory` 退出码 1，修复后退出码 0 且文件为 `Articles/drafts/a／b.md`。`new 'Q&A: "x" <y> |z| ?*'` → `Articles/drafts/Q&A：-＂x＂-＜y＞-｜z｜-？＊.md`。`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清；`cargo nextest run --all-features` → 1719 passed / 1 skipped（基线 1715 + 本批 4 条）；`./scripts/check-invariants.sh` → `不变量守卫对齐：31 条（auto 30 / manual 1，上限 2）`；`typos -c _typos.toml src/draft.rs src/bili/cli.rs src/ai.rs` 干净。

**可迁移的部分：** 自由文本一旦要拼进文件名，它就不再是文本而是路径的一部分——必须在拼之前问一句「这个字符在目标平台的文件名里合不合法」。已经知道有坑的人绕开不修，等于把坑留给不知道的人；绕开处留下的注释就是这个坑的说明书。

## 2026-12-13 模型返回的思考过程和外层围栏被原样写进文章文件

**现象：** `src/ai.rs` 的 `send_ai_request` 拿到 `choices[0].message.content` 之后直接 `Ok(content.to_owned())`，`src/ai_workflow.rs` 的 `write_article` / `draft_from_inbox` / `polish_article` / `expand_article` / `ship_ai_article` 全部把这个返回值原样写进文章文件——后三条还是**覆盖**用户已有文章。同一份代码里 `ARTICLE_SYSTEM_PROMPT`（37-58 行）用 ``` 围栏展示 block 模板示例，却没有任何一句「不要把整篇包进围栏 / 不要输出思考标签」。也就是说模型只要多吐一层包装，产物就是「整篇文章在 ```markdown 里」或「前半篇是 `<think>`」，moonpub 会照单全收。默认的 `deepseek-chat` / `gpt-4o` 不吐 `<think>`，所以平时不出事；`[ai] model` 配成 `deepseek-reasoner` 或第三方 OpenAI 兼容网关就会吐。**这一条我没有实测真实模型**（没有 API key，也不该拿真 key 做实验），能钉住的只是清洗行为本身。

**根因：** 缺一层「模型输出 ≠ 文章正文」的边界。Y2A-Auto 在 `modules/utils.py` 里用 `strip_reasoning_thoughts`（138-183 行）+ `strip_code_fences`（186-196 行）处理同一类问题，它面对的是同一个事实：思考模型和兼容网关会把推理过程一起返回。

**修复：** `src/ai.rs` 新增 `clean_model_output(text, source)`，在 `call_ai` / `call_ai_with_images` 的返回值上统一清洗——放在这两处而不是 `send_ai_request` 里，`#[cfg(test)]` 的 mock 早退分支也能端到端验证。手写字节扫描，没有为此引入 regex（`Cargo.toml` 至今没这个依赖）。规则：成对的 `<think>` / `<thinking>` / `<reasoning>` / `<thought>`（大小写不敏感、跨行）整块删除；孤立闭合标签只删标签；`` ```think `` 代码块整块删除；整篇被 ```markdown / md / text / plaintext / 空 info 围栏包住时剥掉外层。做法借自 Y2A-Auto（**GPL-3.0**，只借鉴思路、Rust 独立实现、未搬运任何代码）。

与 Y2A-Auto 有两处有意差异，外加一条 moonpub 独有的保护，理由都是 `polish` / `expand` / `ship --ai` 会**用返回值覆盖用户已有文章**：未闭合的开标签不当作「输出被截断」删到末尾（那会把结果清空，用户文章被空文件盖掉）；清洗结果为空时返回原文，绝不把非空输出变成空文件；`source`（喂给模型的用户原文）里本来就出现思考标签时不做成对删除，只剥外层围栏——一篇讲 LLM 推理标签的文章会把自己的示例当思考过程删掉。外层围栏的白名单判据也比 Y2A-Auto 的「以 ``` 开头就剥」保守：整篇就是一个 ```rust 代码块是合法输出，不能误伤。

**防复发：** 11 条测试。`model_output_keeps_reasoning_tags_the_source_article_mentions` 与 `model_output_never_empties_a_non_empty_response` 钉住上面三处差异；`model_output_keeps_tags_that_only_look_like_reasoning` 钉住整名匹配（`<think>` 不能吃掉 `<thinking`，`<thinker>` 不是思考标签）；`model_output_leaves_a_normal_article_untouched` 钉住正常文章（含内部代码块）零改动。这批测试当场抓到一个真 bug：成对删除时漏了 `out.push_str(&text[pos..start])`，把开标签**之前**的正文一起丢了——只有「标签前有正文」的用例能抓住，标签在开头的用例全绿。

**证据：** 2026-12-13 实测：`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清；`cargo nextest run --all-features` → 1730 passed / 1 skipped（基线 1719 + 本批 11 条）；`cargo nextest run --all-features ai::` → 19 passed；`./scripts/check-invariants.sh` → `不变量守卫对齐：32 条（auto 31 / manual 1，上限 2）`（新增 id 32）；`./scripts/check-gates.sh` → `OK：9 道门禁与 check 链一致、均有覆盖方式`；`./scripts/lint-docs.sh --changed` → `Summary: 0 issues in 0 files`；`typos -c _typos.toml src/ai.rs invariants.toml docs/ENGINEERING_LESSONS.md docs/ENGINEERING_LESSONS_ZH.md` 干净。参考仓库 `target/y2a-ref`（commit `802f7cd`，tag 4.12.3）。

**可迁移的部分：** 模型的返回值是**不可信输入**，和用户输入、HTTP 响应体同级：能直接落盘、能覆盖用户文件的东西，必须先过一层「这是不是我要的正文」的判据。判据要往保守一侧偏——宁可留下一段看得见的思考文本，也不要写出一个空文件。借鉴 GPL 仓库时只取思路不取代码，并且把「为什么和原实现不一样」写进注释，否则下一个人会以为差异是漏抄。

## 2026-12-13 失败退出码只有一个 1：脚本分不出「改参数」和「先跑上一步」

**现象：** 任何失败 moonpub 都以同一个退出码 1 结束，`tests/json_error_contract.rs` 里所有断言只写 `!output.status.success()`——「非零」是唯一契约。真实后果是脚本拿不到任何可分支的信息：`moonpub badcmd`（用法错，改命令行就行）和 `moonpub push nope.md`（缺 `draft.json`，得先跑 `render`）在 `$?` 上完全一样，调用方只能去解析 stderr 的散文。`error/v1` 里也没有对应字段，读 stdout 的 Agent 与读 `$?` 的脚本拿的是两份互不相干的信息。**这不是一次线上事故**，是借鉴时对照出来的缺口：moonpub 从没把退出码当成接口。

**根因：** `fn main() -> anyhow::Result<()>` 用的是 std 给 `Result<(), E: Debug>` 的终止实现，退出码恒为 1；`classify()` 只把失败映射到 `ErrorCode`，从没往下再走一步到进程退出码。OpenCLI 在 `src/errors.ts` 里有一张 `EXIT_CODES` 表（0/1/2/66/69/75/77/78/130，sysexits 语义），`CliError` 带 `exitCode`，`ErrorEnvelope` 里也带 `error.exitCode`——它面对的是同一个事实：CLI 的退出码是给脚本看的接口，不是「有没有失败」的布尔。

**修复：** `ErrorCode::exit_code()` 穷尽 match（无通配臂，新增码漏分类会编译不过）：`2` 用法错（MissingCommand / MissingValue / UnknownOption / UnknownCommand / InvalidNumber / InvalidThemeName / InvalidCoverStyle / InvalidArticlePath）、`65` 数据错（InvalidCsv / InvalidMediaId / PhotoVisionInputInvalid / ImagePrepFailed / StaleRender）、`66` 缺输入（NoDraftJson / NoHtml / EvidenceMissing）、`69` 环境不可用（CoverGalleryFailed）、`77` 权限 / 登录态（CookieSessionRequired）、`78` 配置（MissingEnvVar / ConfigExists / CookieAuthUnsupported / PhotoVisionProviderUnsupported / ImageGenerationProviderUnsupported），其余 `1`。`main` 改成 `fn main() -> ExitCode`，自己写 `Error: {error:?}` 到 stderr（与 std 的终止实现逐字一致，纯文本模式的 stderr 与 stdout 行为不变）并返回 `error_exit_code(&error)`；`error_exit_code` 走同一个 `classify()`，所以 `error.exit_code` 与 `$?` 不可能分叉。`help/v1` 的 `error_codes[]` 同步加 `exit_code`，`moonpub help errors` 的文本页多一行 `exit code: N`。新增字段不升 schema 版本（重命名或删除才升）。

**只在分类无歧义时给专属码：** `io_error` / `push_failed` / `bili_api` 留在 1，因为这一层分不出成因（文件不存在 vs 权限不足；IP 白名单 vs 限流 vs 签名被拒）——给专属码等于骗调用方去重试或改配置，比不给坏。`75`（临时失败，等一下重试）和 `130`（SIGINT）有意不启用：moonpub 没有「重试会好」的失败类，Ctrl-C 也不是 moonpub 自己发的码。已知不精确：`invalid_article_path` 同时承载 frontmatter date 写错（`classify()` 有意不单开码）。

**防复发：** 三条单测 + 两条端到端。`every_registered_code_maps_to_a_known_non_zero_exit_code` 把已注册码钉在白名单 `[1,2,65,66,69,77,78]` 里（新增码给了陌生退出码会红）；`the_actionable_classes_keep_distinct_exit_codes` 钉住各类确实互不相同；`envelope_exit_code_is_the_same_number_the_process_exits_with` 遍历 `all_failures()` 断言信封里的数与 `exit_code()` 相同。`tests/json_error_contract.rs` 的 `process_exit_code_is_the_one_reported_in_the_envelope` 用真实二进制跑四组 argv 断言 `output.status.code() == error.exit_code`，`usage_and_missing_input_failures_keep_distinct_exit_codes` 断言纯文本与 `--json` 两种调用方式给同一个码、且成功路径不受影响。登记进 `invariants.toml` id 33。

**证据：** 2026-12-13 实测：`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清；`cargo nextest run --all-features` → 1742 passed / 1 skipped（基线 1730 + 本批 12 条）；`./scripts/check-invariants.sh` → `不变量守卫对齐：34 条（auto 33 / manual 1，上限 2）`（新增 id 33 / 34）；`./scripts/check-gates.sh` → `OK：9 道门禁与 check 链一致、均有覆盖方式`；`./scripts/lint-docs.sh --changed` → `Summary: 0 issues in 0 files`；`typos -c _typos.toml …` 干净。真实二进制逐条对照（文本模式 stdout 为空、stderr 仍是 `Error: …`）：`badcmd` → 2、`push nope.md` → 66、`preflight --strict` → 1、`release-check --strict` → 1、`help` → 0；`--json badcmd` 同样是 2。参考仓库 `target/opencli-ref`（commit `249b403e`，Apache-2.0）。

**可迁移的部分：** 退出码是给脚本的接口，不是「有没有失败」的布尔；一旦决定按类别给码，就必须让「进程退出的数」和「信封里报的数」出自同一个函数，否则两份会分叉，而且两边都以为自己拿的是权威答案。分类不确定时留在通用码——一个骗人去重试的专属码比没有码更坏。

## 2026-12-13 JSON 端点回页面时只报语法错：登录墙、限流页和坏 JSON 长得一样

**现象：** 微信 / B 站 / cookie 通道的 JSON 端点一旦回了 HTML（登录墙、限流页、WAF 挑战页），moonpub 报的是 `create_draft: expected value at line 1 column 1` 这类 serde_json 原文。操作者看不出该重新登录、该等一等、还是该去改代码——三种成因在报错里长得一模一样。15 个解析点（`src/wechat.rs` 9 处、`src/bili/client.rs` 4 处、`src/bili/upload.rs` 1 处、`src/push_browser.rs` 1 处）各写各的 `serde_json::from_str(...).map_err(...)`，消息前缀还不统一。**这一条我没有用真实凭据触发过登录墙或限流页**（没有也不该拿真凭据做实验），能钉住的只是判据与报错形态。

**根因：** 缺的是判据，不是信息量。JSON 的第一个非空白字符只能是 `{`、`[`、`"`、数字或 `t`/`f`/`n`——**不可能是 `<`**；所以「解析失败 + 开头是 `<`」就足以判定服务端回的是页面。OpenCLI 的 `LoginWallError`（`src/errors.ts`）存在的理由写在它的 docstring 里：naive `JSON.parse` 对 HTML 体只会给出 cryptic 的 `SyntaxError: Unexpected token '<'`，调用方无从判断该重新登录还是等一等。

**修复：** `src/http_client.rs` 新增两个 `pub(crate)` 助手：`response_body_is_markup(body)`（去空白与 BOM 后看第一个字符是不是 `<`）与 `body_preview(body, max_chars)`（折叠空白、按**字符**截断、超长补 `…`，与 `bili::client::clip` 同一套口径）。助手落在 `http_client` 而不是各自的模块，是因为 `tests/module_boundaries.rs` 只允许 `bili` 看见 `http_client / error / media_meta / 自己的子模块`——共享判据只能放在这一层。`src/wechat.rs` 新增 `parse_response(op, body)` 替掉 9 处响应解析点；`src/bili/client.rs` 新增 `not_json_response(what, body, source)` 替掉 5 处；`src/push_browser.rs` 的 cookie 通道解析错误加同一个分支。**判据只判形态、不猜成因**：报错里写 `got an HTML/XML page (login wall, rate limit or WAF challenge)` 加一段 200 字符预览，是登录态过期还是被限流由操作者看着预览自己判断。`src/wechat.rs` 里读本地 `draft.json` 的那一处**刻意不改**——那不是 HTTP 响应体，报「页面」是错的。

**防复发：** 双向断言，缺一个方向就会退化成「一律报页面」。`markup_detection_only_looks_at_the_first_non_blank_character`（含 `{"code":0,"html":"<html>"}`、`["<html>"]` 这种正文里带标签的合法 JSON 不误判）、`body_preview_collapses_whitespace_and_truncates_by_characters`（`body_preview("登录墙页面请重新登录", 4) == "登录墙页…"`，按字符不按字节）；`an_html_response_is_reported_as_a_page_not_as_a_syntax_error` 与 `a_broken_json_response_keeps_the_parser_message` 在微信、B 站两边各钉一次「页面报页面、坏 JSON 保留解析器原话」。登记进 `invariants.toml` id 34。**已知边界**：判据只认开头是 `<` 的形态，纯文本限流页（如 `429 Too Many Requests`）抓不到——测试里正是把它钉成「不是 markup」，避免下一个人以为它是漏网的。

**证据：** 2026-12-13 实测：门禁同上（fmt / clippy 全清、`cargo nextest run --all-features` → 1742 passed / 1 skipped、`check-invariants.sh` 34 条、`check-gates.sh` 9 道、`typos` 干净）。B 站侧的断言把预览钉成折叠后的单行：`<!DOCTYPE html> <html><body>429</body></html>`。参考仓库 `target/opencli-ref`（commit `249b403e`，Apache-2.0，`@jackwener/opencli` v2.1.0）。

**可迁移的部分：** 「解析失败」不是一种失败，是一类失败的共同外观——在报错之前先问一句「它本来该是什么」。判据要挑**不可能撞车**的那个特征（JSON 首字符不可能是 `<`），而不是去匹配「登录」「限流」这些会变的文案。反方向必须一起钉：把判据放宽成「解析失败就报页面」，会把格式问题伪装成登录墙。

## 2026-12-13 报错里带着 AppSecret：ureq 的 `Display` 会把完整 URL 写进错误串

**现象：** 微信 token 端点（`?grant_type=client_credential&appid=…&secret=…`）一旦连接失败，moonpub 打到 stderr 的那一行就是 `network error: get_access_token: http://…/cgi-bin/token?grant_type=client_credential&appid=wx…&secret=<AppSecret>: …`——AppSecret 原样进了终端、`--json` 的 `error.message`、以及用户复制贴进 issue 的那段文字。同一类还有四条：其余微信端点的 `access_token`、cookie 通道每个 URL 的 `token=<微信后台 token>`、B 站投稿的 `csrf=<bili_jct>`、远程封面与 AI 图片下载用的预签名地址（`?sig=` / `?token=`）。**这不是用户报障**，是借鉴 Agent-Reach 时对照 `utils/text.py::scrub_url_credentials` 查出来的；更难看的是我自己第一轮只接了微信与 B 站，cookie 通道、封面下载、AI 图片下载三条通道的 `{e}` 原样留着——第一次修复只覆盖了「我想到的那几条」，直到把全仓的请求调用点扫了一遍才补上。

**根因：** ureq 2.12.1 的 `Display` 把 URL 当成错误上下文的一部分：`impl Display for Error` 的 `Error::Status` 分支写 `write!(f, "{}: status code {}", response.get_url(), status)`，`impl Display for Transport` 写 `if let Some(url) = &self.url { write!(f, "{}: ", url)?; }`，而 `src/request.rs` 给**每一个**连接错误挂上 URL（`unit::connect(unit, true, reader).map_err(|e| e.url(url))`）。所以只要把 `e.to_string()` 或 `{e}` 拼进报错，query 就跟着走了。`Response::into_string` / `into_json` / `into_reader` 返回的是 `io::Error`、不带 URL——泄漏通道只有 `.call()` / `.send_*()` 的 `ureq::Error` 这一条，`Proxy::new` 的错误也不带。

**修复：** 两层。①`src/http_client.rs::error_text(&ureq::Error)` 根本不产出 URL：Status 只报 `HTTP status {code}`，Transport 报种类 + 消息 + 底层 `source`（末尾再过一遍 scrub）；调用点自己已经标了操作名（`get_access_token` / `http_post` / `upload_image` / `GET <path>` / `下载封面失败`），丢掉 URL 不损失可诊断性。全仓 15 个发起请求的调用点（微信 3、B 站 9、cookie 通道 2、AI 3、封面下载 2）一律走它或 `error_status_and_body()`。②`scrub_url_credentials()` 兜住**不可信文本**：服务端 `errmsg`、响应体预览、cookie 通道印出来的 `raw:`、AI 图片响应里那份 `{json}`（`data[0].url` 本身就是一个带 SAS 签名的预签名地址）。脱敏只抹**值**、保留键名与 path，只认 URL 上下文（`?` / `&` / `#` 之后的键值对）；敏感键清单 `SECRET_QUERY_KEYS` 前 15 个来自 Agent-Reach（MIT），`csrf` 与 `auth` 是 moonpub 自己的。手写实现、不引正则。

**防复发：** 三层守卫。①`tests/http_policy.rs::ureq_errors_never_reach_a_message_unscrubbed` 扫源码：发起请求的行（`.call()` / `.send_string(` / `.send_json(` / `.send_bytes(` / `.send_form(`，不收裸 `.send(`）往后 10 行内必须出现 `error_text(` 或 `error_status_and_body(`，否则红。它自带自检 `the_error_scanner_catches_an_unscrubbed_call_site`：喂一条故意违规的样本证明它会红、喂一条接了 `error_text` 的样本证明它不误报，并断言全仓至少有 15 个请求调用点（`REQUEST_CALLS` 过时了会红）。**这条守卫第一次跑就抓出我上一轮漏掉的 7 个调用点**。②`src/http_client.rs::error_text_never_carries_the_request_url` 先断言 `error.to_string()` 里确实有 `secret=APPSECRET`（证明泄漏前提成立）再断言 `error_text` 不含它——不先钉前提，这条测试在 ureq 哪天改了 `Display` 之后会变成恒绿。③微信 / B 站 / cookie 通道各有一条端到端泄漏回归。登记进 `invariants.toml` id 35。**已知边界**：源码扫描是启发式，只看窗口里有没有安全出口，抓不到「调了 `error_text` 却把结果丢掉」；脱敏只认 URL 上下文，裸写在句子里的 `csrf=xxx` 不动（放宽到任意 `key=value` 会把 `errcode=40164` 这类诊断文本抹掉）；也不实现 Agent-Reach 的裸 userinfo 规则（会把 `mailto:` 打掉）。

**证据：** 2026-12-13 实测：`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清（clippy exit=0）；`env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run --all-features` → 1765 passed / 1 skipped（上一轮 1761 + 本批 4 条：2 条 push_browser 泄漏回归 + 2 条 http_policy 源码扫描）；`./scripts/check-invariants.sh` → `不变量守卫对齐：36 条（auto 35 / manual 1，上限 2）`（id 35 的 also 从 5 条加到 9 条）；`./scripts/check-gates.sh` → `OK：9 道门禁与 check 链一致、均有覆盖方式`；`taplo fmt --option reorder_keys=true invariants.toml` exit=0。参考仓库 `target/agent-reach-ref`（commit `3bf3f00`，MIT，v1.6.2）。**数字的边界**：`1765` 是**混合工作区**数字——基线里已经含另一会话未提交的 `src/property_tests.rs` 一条，不是某个提交的证据；全量是在剔除 `WECHAT_APPID` / `WECHAT_SECRET` 的 shell 里跑的（那个 shell 导出了真实凭据，带着跑会让微信相关测试红）。

**可迁移的部分：** 「错误消息里有没有凭据」不能靠记忆判断，得先把**谁会产出带 URL 的错误**查清（这里是读 ureq 的 `Display` 实现，不是猜），再把全仓的调用点一次性扫完——只修想到的那几条，下一轮就会发现自己漏了三条。另外两层防御要分工：一层让凭据**根本产不出来**（`error_text` 不带 URL），一层兜住已经不可信的文本（服务端响应体）；只做后者，就得信任每一个调用点都记得调用它，而「每一个调用点都记得」正是最容易失真的假设。

## 2026-12-13 playwright 会话泄漏与看不见的回退：失败一次就多一个开着的浏览器

**现象：** `moonpub radar scrape` 的首选后端是 playwright-cli、备选是 curl。两个缺陷：①`open` 成功、`snapshot` 启动失败时，旧代码用 `?` 早退，`close` 那一行**根本执行不到**——而 `playwright-cli` 用的是持久会话、不靠进程退出回收，于是每次失败泄漏一个开着的 headless 浏览器。②playwright 的三个调用（`open` / `snapshot` / `close`）**一个超时都没有**（curl 一直有 `--max-time 15`），卡住时整条命令永久停住。③回退不可审计：playwright 的失败被整个塌成 `None`，用户只看得到 curl 的结果，无从知道页面来自哪个后端、另一个为什么没用上。

**根因：** 三个都是「首选 + 备选」这种结构的常见写法。`?` 早退把「已经开了一个会话」这个**副作用**忘在身后；`output()` 是阻塞的、没有时限，而输出大于管道缓冲时不读会让子进程卡在写上、我们却以为它超时；失败原因被塌成 `None` 是因为「回退路径只要知道成没成」，但操作者需要知道的是「为什么没成」。

**修复：** ①**只要 `open` 成功就无条件 `close`**，无论 `snapshot` 成败；反向也钉住：`open` 没成功就不许发 `close`。②自己实现执行器 `run_command`：spawn + 两个读管道线程（边跑边读，避免管道满死锁）+ 轮询 `try_wait` + 到点 `kill` + `wait`，超时后**不 join** 读线程（孙进程可能还持着管道）；`PLAYWRIGHT_TIMEOUT` 30s、`POLL_INTERVAL` 50ms。执行器是 `fn` 指针类型的 `CommandRunner` seam，测试注入假执行器，不需要真的装 playwright。③`Fetched` 带 `backend` 与 `attempts`，输出里说明页面来自哪个后端；两个后端都失败时把**每一个**原因都摆出来。curl 自身失败（`AppError::Io`，如 curl 不在 PATH）时**保持原错误变体**——对外错误码与 `next_step` 是协议，`Io` 指的是 `moonpub doctor`，换成 `PushFailed` 会把用户指向 `moonpub wechat-health`。借鉴 Agent-Reach（MIT）`runtime/dispatch.py` 的 `attempts`（「so the fallback is auditable」）与 `_pick_error`（「a real error beats 'not installed'」）。

**防复发：** 8 条测试。`playwright_session_is_closed_even_when_the_snapshot_fails` / `playwright_is_not_closed_when_open_never_succeeded`（两个方向都钉，缺一个就会退化成「一律 close」或「一律不 close」）；`a_missing_binary_and_a_real_failure_read_differently` / `a_missing_binary_is_reported_as_missing`（「没装」与「装了但失败」必须读起来不一样）；`a_hung_command_is_killed_at_the_deadline` / `a_chatty_command_does_not_deadlock_on_a_full_pipe`（都是 `#[cfg(unix)]`）；`a_total_failure_reports_every_backend_it_tried`（跑真 curl 打 `http://127.0.0.1:1/`）；`a_successful_attempt_names_the_backend_that_served_the_page`。登记进 `invariants.toml` id 36。**已知边界**：超时与管道死锁那两条是 `#[cfg(unix)]`，按登记表规则（`also` 与 `guard` 都拒绝条件编译符号）**不能登记**，已在 id 36 的 `why` 里写明；playwright 回退在真实环境下本轮**未实测**（需要 `playwright-cli` 在 PATH 里），守卫用的是注入的假执行器。

**证据：** 2026-12-13 实测：门禁同上（fmt / clippy 全清、`cargo nextest run --all-features` → 1765 passed / 1 skipped、`check-invariants.sh` 36 条、`check-gates.sh` 9 道）。`cargo nextest run --all-features radar::scrape` → 28 条全绿（原 20 + 新 8）。参考仓库 `target/agent-reach-ref`（commit `3bf3f00`，MIT）。

**可迁移的部分：** 「首选 + 备选」的结构里，三个东西最容易丢：**已产生的副作用**（开了就得关，不靠早退后的进程回收）、**时限**（子进程的每一个调用都要有，不能只给备选后端加）、**失败轨迹**（每个后端为什么没用上，要能逐条摆出来）。还有一个容易忽略的反向约束：回退失败时**不要顺手统一错误变体**——错误码与 `next_step` 是对外协议，把「curl 不在 PATH」包成「推送失败」会把用户送到一个不相干的诊断命令。

## 2026-12-13 我以为的缺口一半已经存在：先读「本模块不做什么」再动手

**现象：** 推文推荐一个「把 B 站视频变成 AI 学习笔记」的 Chrome 扩展，我读完 README 就准备造「视频 → 逐字稿」。全仓 `grep 字幕` 零命中，看起来是整块空白。真正动手前读 `src/intake_video.rs` 才发现 moonpub 已经有 `intake video <url> [--vault <dir>] [--draft]`：它调外部 `vkh` 的 `vkh check <url> --json`，只在 vault 已处理过时复用逐字稿；新来源返回 `AppError::VideoSource`（退出码 1），而文件头的契约明写「这里不会凭空生成素材，也不会为了生成草稿重新转写一遍」。也就是说「视频 → 逐字稿」不是缺口，而是**有意不做**的事。

**根因：** 我用「有没有同名功能」判断缺口，而正确的判据是「现有契约把什么划在门外」。`intake video` 的门外是「新来源」——vkh 说没归档时 moonpub 什么都做不了；而此时平台字幕可能已经存在、根本不需要转写。真正的缺口在门外那一侧，不在门里。

**修复：** 新增 `moonpub bili subtitle <bvid> [--page <n>]`（`src/bili/subtitle.rs`）：把平台**已有**的字幕变成带时间戳的 Markdown 文稿，不下载视频、不转写音频、不调大模型。落在 `Risk::PrivateRead`（AI 字幕要登录后才生成），字幕**文件**走不带任何 Cookie 的 `BiliClient::get_url_anonymous`，stdout 不印 `risk:` 行。参考实现里的 AI 总结（三档长度、流式、prompt）不移植：moonpub 已有 `write` / `expand` / `polish`，把不可验证的生成内容塞进一条只读命令会模糊「素材 / 成品」的边界。

**防复发：** 开工前先读目标模块文件头与契约里「不做什么」那几句，再决定缺口在哪；`grep` 只能证明「没有这个词」，证明不了「没有这件事」。另外两条这次也各钉了一次：分段判据在**追加之后**才检查，所以越界那一行算进前一段——我按「越界就切」写断言，第一次跑就红在断言上而不是代码上，改正后的断言反过来钉住「任何一段的文本都不能为空」（空段会渲染成一行光秃秃的 `[mm:ss]`，人读到会以为字幕缺了一句）。

**证据：** 2026-12-13：新增 `src/bili/subtitle.rs`（15 条测试，其中 3 条打本地 mock 的端到端）、`src/bili/client.rs` 新增 `player_subtitles` / `get_url_anonymous`、`src/bili/cli.rs` 新增 `Subtitle` 变体与 1 条解析测试（本批共 16 条）。门禁：`cargo fmt --all -- --check` 与 `cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 全清；`env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run --all-features` → **1781 passed / 1 skipped**；`./scripts/check-invariants.sh` → `不变量守卫对齐：37 条（auto 36 / manual 1，上限 2）`。**边界**：端点链路的一手来源是 `qishuai6/bilibili-summarizer`（MIT，第三方 Chrome 扩展），**不是官方文档**，也没有在真实账号上验证过——守卫打的是本地 mock，任何文档、进度或输出都不得把它写成「已验证」。

**可迁移的部分：** 「有没有这个功能」和「这件事该不该由这个模块做」是两个问题。契约里「不做什么」的那几句，往往正是缺口的说明书：门外那一侧才是新功能的落点。

## 2026-12-13 本地 mock 的 accept 没有超时：变异测试把「抓住」记成了「超时」

**现象：** 给 `src/bili/subtitle.rs` 跑变异测试（`./scripts/mutants.sh --module bili/subtitle --lib`，73 个变异体），结果不干净：**抓住 53 / 存活 7 / 超时 7 / 无法变异 6**。7 个超时里没有一个是真超时——`fetch_markdown` 被换成 `Ok(String::new())`、`page_target` 提前返回错误、`normalize_subtitle_url` 把地址换成空串，这些变异体都会让被测代码**少发一个请求**，而 mock 线程正阻塞在 `listener.accept()` 上等那条永远不会来的连接，测试于是挂到工具的 120 秒上限。

**根因：** `accept()` 本身没有超时。测试里 `fetch_markdown(...).expect(...)` 先执行、`handle.join()` 后执行，所以「主线程已经知道结果不对」和「mock 线程还卡着」之间没有因果关系——主线程断言通过（或 panic）之后，进程被一个永不返回的线程拖着。`mutants.toml` 里早有一条同族教训（「并行度会把抓住误报成超时」），但那一条讲的是**并行把慢测试拖过阈值**；这一条是**测试自己会挂**，两者成因不同、修复也不同。

**修复：** `accept_within()`：listener 设成 nonblocking，循环 `accept()`，`WouldBlock` 就睡 10ms，超过 `ACCEPT_TIMEOUT`（5 秒）就 panic 并说明「被测代码少发了请求，或打到了别处」。7 个超时全部变成「抓住」。同一次运行里另外 7 个存活是真缺口，补了三条测试：`segments_split_on_the_exact_boundary_and_never_on_the_sum`（上限整不算越界；时长差不能写成「起点 + 终点」，否则一段从第 100 秒开始的字幕每行都会被判越界）、`the_source_url_only_carries_a_page_number_when_it_is_not_the_first`、`a_script_without_dropped_lines_says_nothing_about_them`（`dropped` 为 0 时不能输出「0 行字幕缺少起始时间」）。`format_timestamp` 的 `secs > 0.0` → `>= 0.0` 是等价变异（0.0 的 floor 是 0，与 else 分支的 0 相同），写进 `.cargo/mutants.toml` 并用 `--list` 计数复核：73 → 72，同处另两个算子（`==` / `<`）仍在。

**防复发：** 三条。①**任何起线程的测试夹具，等待外部事件的那一侧必须有超时**——`accept()` / `recv()` / `join()` 都不会自己醒来，「红」和「挂」只差一个超时。②变异测试的 `Timeout` 先读那条自己的日志再下结论：这一次 7 条全是「已经有断言会红、只是被挂住拖成超时」。③**变异测试管不到模式 arm**：`no_subtitle` 的 `Err(_) =>` 分支不生成变异体，整个函数只有一个 `Default::default()` 替换（`AppError` 没有 `Default`，编译不过，记成 unviable），所以「登录态查不到时两句都不下结论」这条红线只能靠 `an_unknown_login_state_claims_neither_reason` 看着——变异测试全绿**不等于**每个分支都有人管。

**证据：** 2026-12-13 实测：修复前 73 个变异体 → 抓住 53 / 存活 7 / 超时 7 / 无法变异 6；修复后 72 个（等价变异进 `exclude_re`）→ **抓住 66 / 存活 0 / 超时 0 / 无法变异 6**，脚本 exit 0（`全部被抓住`）。`mutants.out/log/` 73 份日志**全部**含 `Compiling moonpub`，排除了「变异没进二进制、测试跑的是旧产物」这种假阴性（并行 + 共享 `CARGO_TARGET_DIR` 时会出现）。`src/bili/subtitle.rs` 测试从 15 条加到 19 条。登记进 `invariants.toml` id 38。

**可迁移的部分：** 「挂住」和「红」在测试里的差别，往往就是等待外部事件的那一侧有没有超时。变异测试是发现这类夹具缺陷最有效的工具——它会系统性地让被测代码**少做、多做、做错**一件事，而手工写测试只会覆盖自己想到的那几种。另外记住一条边界：变异测试全绿只说明「它生成的变异体都有人管」，模式 arm、超时路径、编译期才能发现的错误它都生成不出来。

## 2026-12-13 测试名叫 dry run，护栏却没人管：判据藏在副作用后面等于没有测试

**现象：** 对 `src/bili/cli.rs` 跑变异测试（`./scripts/mutants.sh --module bili/cli --lib`，105 个变异体），结果不干净：**抓住 62 / 存活 30 / 超时 0 / 无法变异 13**。30 个存活里最刺眼的是这一组：`run_submit` / `run_post_images` 里那行 `if Risk::Mutating.mutates() && !plan.execute` 的两个算子（`&&`→`||`、`delete !`）都活着，`run_whoami` 里 `!from_env && !from_session` 的四个算子也全活着。

**根因：** 这两条命令**都有**测试，名字里还带着 dry run：`submit_is_dry_run_unless_execute_is_passed`、`post_images_collects_every_image_and_stays_dry_run_by_default`。但它们断言的是**解析出来的** `plan.execute` 是 true 还是 false——那是「开关有没有被解析到」，不是「护栏自己怎么判」。判据写在执行函数里，而执行函数要真凭据才跑得到，于是判据那一行没有任何测试经过。`&&`→`||` 之后 `mutates()` 恒为 true，`true || !execute` 恒真，`--execute` 就**静默失效**：命令照常跑、照常打印预演，人以为稿子发出去了，其实没有。`delete !` 反过来，不带开关也真上传。

**修复：** 不是给 `run_submit` 写一条打网络的测试，而是把判据**抽成纯函数** `is_dry_run(risk, execute)`，两条命令共用，再用一个四组合的表驱动测试钉住；同一轮把 `run_whoami` 的两段判据抽成 `env_cookie_is_usable`（空白 `BILI_COOKIE` 不算配置）和 `has_no_credentials`（两个来源都没有时不发请求）。抽出之后变异体从「藏在要凭据的函数里」变成「纯函数里的四个算子」，全部被抓住。剩下 15 个「整个函数体换成常量返回」的存活（`run_*` × 14 + `account_for`）是单测不可达（网络 / 凭据 / 浏览器），写进 `.cargo/mutants.toml` 并在注释里写明它们**不是等价变异**、只是不可达，以及复核办法。另外 7 个真缺口一并补掉：`--size` 与 bvid 长度的上限都是「超过」而不是「达到」（恰好等于上限必须通过）、`render_search` 在 `not_videos == 0` 时不能印那句说明、`StatWhat::name` 与 `parse` 必须互为逆、形状变了时原始 JSON 必须真的印出来。

**防复发：** 三条。①**「参数解析与执行分离」的 CLI，解析层的测试全绿不代表执行层的判据有人管**——判据只要写在需要外部副作用的函数里，就等于没有测试；抽成不需要凭据的纯函数，是唯一能测的办法。②读到「整个函数体被替换成常量返回」的存活变异体（`with Ok(String::new())`）先别急着 exclude：那只是说「这个函数要网络 / 凭据 / 浏览器」，函数**里面**的判据往往可以抽出来测；先抽判据，剩下真正不可达的再排除。③排除要写清它是「单测不可达」而不是「等价变异」，并写明复核办法——本轮那两条按函数名而非行号匹配（行号每改一次文件就漂移），代价是将来某个 `run_*` 变成纯函数时会被静默盖住，所以注释里写死了「给任何 `run_*` 补上单测后必须跑 `--list` 复核」。

**证据：** 2026-12-13，实测：第一轮 105 个变异体 → 62 抓住 / 30 存活 / 0 超时 / 13 无法变异（脚本 exit 1）。30 个存活的构成：**15 个整函数替换 + 8 个执行层判据 + 7 个纯函数真缺口**。修完（抽三个纯函数 + 补 4 条测试 + `exclude_re` 排除 15 个）后变异体变成 109 个，`--list` 计数核实 109 → 94、三个新函数的 12 个变异体未被误伤；重跑 **94 个 → 81 抓住 / 0 存活 / 0 超时 / 13 无法变异，脚本 exit 0（全部被抓住）**，`mutants.out/log/` 的 95 份日志全部含 `Compiling moonpub`（排除「变异没进二进制、跑的是旧产物」这个假阴性）。`src/bili/cli.rs` 的测试从 25 条涨到 29 条。`invariants.toml` id 19 补 `also = the_execute_guard_only_runs_when_both_halves_agree`，新增 id 39 登记 whoami 的两条判据（39 条，auto 38 / manual 1）。

**可迁移的部分：** 「测试名字里有那个词」和「测试真的管住了那个词」是两件事。变异测试最狠的地方就在这里：它不看你的测试叫什么，它把判据改错，看有没有人红。判据藏在副作用后面，是这一类假绿最常见的成因。

## 2026-12-13 同一个夹具缺陷在隔壁又长了一遍；我按行:列拼日志名读错了日志

**现象：** 给 `src/bili/client.rs` 跑变异测试（`./scripts/mutants.sh --module bili/client --lib`，79 个变异体），结果不干净：**抓住 34 / 存活 28 / 超时 13 / 无法变异 4**。我第一眼把 13 个超时判成「真挂住」，理由是 `mutants.out/timeout.txt` 里没有 FAILED 字样。

**根因：** 两条，各错一次。① `src/bili/client.rs` 的三个 mock helper（`mock` / `mock_recording` / `mock_counting`）的 `listener.accept()` 都没有超时——和上一轮 `subtitle.rs` **是同一个缺陷，只是换了个文件又长了一遍**：被测代码少发一个请求时 mock 线程永久阻塞，主线程 `handle.join()` 跟着阻塞，整轮被工具的 120 秒上限 SIGTERM 打断。② 我读日志的方式是错的：按「行:列」自己拼 `src__bili__client.rs_line_287_col_52.log`，而同位置的第二个变异体带 `_001` 后缀，我打开的是**另一个变异体**的日志（那份里确实有 `FAIL`），于是「日志里没有 FAILED」这个前提本身就是假的。改用 `mutants.out/outcomes.json` 里每条的 `log_path` 逐个打开后，13 份日志**全部**含 `FAILED` 与 `Summary [`，全部是 `Test phase duration = 120.0s` + `SIGTERM [118s]` + `*** result: Timeout`：变异体早被抓住，只是被挂住拖成了超时。

**修复：** `ACCEPT_TIMEOUT`（5 秒）+ `accept_within()`，三个 helper 的 `accept()` 全部换掉（与 `subtitle.rs` 那份同款实现）。28 个存活分三类：**8 个判据 + 13 个整函数替换 + 7 个纯函数缺口**。判据与缺口靠**抽纯函数 + 表驱动测试**修掉——`is_risk_code`（`RISK_CODES` 少一个元素、或把负号删掉，之前没有任何测试会红）、`within_ttl`（恰好到期算过期）、`fingerprint_from`（空 buvid 不算取到）、`url_with_query`（空 query 不留 `?`），另补 `redact` / `clip` / `now_nanos` 的直接测试。13 个「整个函数体换成常量返回」是单测不可达（要真实账号或网络），按函数名写进 `.cargo/mutants.toml`，注释里写明**不是等价变异**、不可达的理由分哪两种、以及复核办法。

**防复发：** 四条。①判读 `Timeout` 必须按 `outcomes.json` 的 `log_path` 打开那份自己的日志，不要自己拼文件名——同位置第二个变异体带 `_001` 后缀。②**同一个夹具缺陷会在隔壁文件里再长一遍**：修完一处要横向 grep 同款写法（`grep -n 'listener.accept()' src/`），别等下一次变异测试再发现一遍。③**间接覆盖不等于直接覆盖**：`redact` 的两个常量返回此前存活，不是因为没人测，而是 `http_failure_never_echoes_credentials_from_the_error_body` 的 `body` 位恰好也带着同一条路径，断言靠 body 也能成立——那条测试存在，但它守的不是 `redact` 本身。④排除「整函数替换」时要写清是「单测不可达」还是「等价变异」，并写明复核办法；按函数名匹配更耐用，代价是将来同名函数变成纯函数时会被静默盖住。

**证据：** 2026-12-13 实测：第一轮 79 个变异体 → 34 抓住 / 28 存活 / 13 超时 / 4 无法变异（脚本 exit 1）。修完（抽四个纯函数 + 补 8 条测试 + `exclude_re` 排除 13 个）后变异体变成 86 个，`--list` 计数核实 86 → 73（正好少 13，同族可测的 `post_json` / `post_multipart` / `get_url_anonymous` 六条仍在）；重跑 **73 个 → 68 抓住 / 0 存活 / 0 超时 / 5 无法变异，脚本 exit 0（全部被抓住）**。`src/bili/client.rs` 的测试从 23 条涨到 31 条。`invariants.toml` 变成 40 条（auto 39 / manual 1）：id 22 补 `also = a_fingerprint_needs_both_buvids_and_neither_may_be_empty`，id 35 补 `also = redact_drops_the_query_and_keeps_a_bare_url`，新增 id 40 登记风控码白名单。`docs/TEST_COVERAGE_ZH.md` 补了判读纪律。

**可迁移的部分：** 一个缺陷第一次出现在某个文件里，是意外；第二次出现在隔壁文件里，是流程问题——修完要横向 grep 同款写法。而「我读的那份日志」和「这条变异体自己的日志」不是一回事：工具已经给了 `log_path`，自己拼文件名省下的那几秒，换来的是一次方向完全错的诊断。

## 2026-12-13 测试断言了枚举相等，却没人断言枚举被渲染成什么

**现象：** 对 `src/bili/auth.rs` 跑变异测试（`./scripts/mutants.sh --module bili/auth --lib`，27 个变异体），结果不干净：**抓住 19 / 存活 2 / 超时 0 / 无法变异 6**。两个存活是同一个函数：`CredentialSource::label` 的两个「整个函数体换成常量返回」（空串与 `xyzzy`）。这个文件没有假超时——它没有 mock 夹具。

**根因：** `label()` 本身是纯函数，不读网络也不读凭据，但它的**唯一调用方**是 `cli.rs::run_whoami`，而那条路径要真实凭据才跑得到，所以没有任何单测经过它。而 `pick` 的四条测试断言的是 `source == CredentialSource::Env`——断言的是**枚举值**。`label()` 恰好是从枚举到「给人看的那行字」的一步，正好落在断言的盲区里：`whoami` 的 `source:` 后面变成空白，操作者无从确认「换个账号试一次」到底换没换成，而写路径（`bili images --execute`）会把内容发到平台上。

**修复：** 补一条 `the_source_label_names_where_the_credential_came_from`：Env 的文案必须等于 `COOKIE_ENV`、Session 的文案必须含 `saved session` 与 `bili-session.json`、两者必须互不相同。两个存活全部变成抓住。auth.rs 不需要写 `exclude_re`：`from_env` / `resolve` / `from_cookie` / `pick` / `broken_env_with_session` / `missing` 的常量返回都因为 `BiliAccount` / `AppError` 没有 `Default` 而编译不过（6 个 unviable），本来就不该算作缺口。

**防复发：** 三条。①**断言要落在「给人看」的那一层**：凡是 label / name / as_str / Display 这类映射，只断言枚举相等不够——枚举对了、印出去的字没了，一样是信息丢失；这与上一轮「判据藏在副作用后面」不同，那条是判据跑不到，这条是断言停在上游。②横向 grep `listener.accept()` 之后还有三处，要逐个判读而不是一律照抄修法：`image_post.rs` 已经用「`wait_for_requests` 的断言在 `handle.join()` 之前 panic」规避（等不到请求就红，不会挂）；`mock_wechat.rs` 用 nonblocking + 20 秒 deadline + 不返回 handle 规避；**`src/http_client.rs:407` 仍未修**（阻塞 `accept()` + 末尾 `join`，read timeout 被变异成 `None` 时会挂住），本轮只记录、没动它。③同一个「等待外部事件没有超时」的问题在四个文件里有三种不同的规避方式，所以修法得先看清那个夹具到底会不会 `join`。

**证据：** 2026-12-13 实测：第一轮 27 个 → 19 抓住 / 2 存活 / 0 超时 / 6 无法变异（脚本 exit 1）；补一条测试后重跑 **27 个 → 21 抓住 / 0 存活 / 0 超时 / 6 无法变异，脚本 exit 0（全部被抓住）**，`mutants.out/log/` 的 28 份日志全部含 `Compiling moonpub`。`src/bili/auth.rs` 测试 16 → 17 条。`invariants.toml` 新增 id 41（41 条，auto 40 / manual 1）。

**可迁移的部分：** 一条断言管的是它写下来的那个东西。`assert_eq!(source, CredentialSource::Env)` 管的是「解析选了谁」，不管「人看到什么」；从数据到文案的那一步如果没有自己的断言，就是这条链路上的暗区。

## 2026-12-13 拿被测常量去构造输入：补了测试之后，那三个变异体照样活着

**现象：** 对 `src/bili/publish.rs` 跑变异测试（`./scripts/mutants.sh --module bili/publish --lib`，30 个变异体），第一轮 **抓住 15 / 存活 15 / 超时 0 / 无法变异 0**。15 个存活的形状很清楚：4 个是常量 `COVER_MAX_BYTES = 10 * 1024 * 1024` 的 `*` 换成 `+` / `/`、3 个是 `size > COVER_MAX_BYTES` 的 `==` / `<` / `>=`、1 个是 `chars > TITLE_MAX_CHARS` 的 `>=`、2 个在 `check_readable`（`delete !` 与 `==`→`!=`）、2 个在 `render_plan` 的 `delete !`、3 个是 `upload_cover` / `submit` 的整函数替换。我补了 5 条测试（含真实文件夹具）并把 3 个整函数替换登记进 `exclude_re`，`--list` 从 30 降到 27。重跑：**24 抓住 / 3 存活**，exit 1——而这 3 个存活，恰好就是我刚「补好」的那个常量。

**根因：** 我写的断言是 `vec![0xFF; COVER_MAX_BYTES as usize]` 与 `COVER_MAX_BYTES as usize + 1`，也就是**拿被测常量去构造输入**。常量被变异之后输入跟着一起变：`10 * 1024 + 1024` = 11264，测试就写一个 11264 字节的封面，于是「恰好等于上限必须通过」与「多一个字节必须拒」两头都还成立，测试照绿。这不是判据没跑到，而是断言自己绑在了被测对象上——**自指的测试等于没写**。三条里 `36:40` 的 `+`（11264）与 `/`（10）会被「恰好 10 MiB 必须通过」抓住，`36:33` 的 `+`（1048586，比真值大 10）则要靠「多一个字节必须拒」那一头；还有一个 `36:33` 的 `/`（`10 / 1024 * 1024` 整数除法下是 0）**侥幸被抓住**，因为 0 字节先撞上了 `check_readable` 的「空文件」判据，跟本条要测的上限毫无关系——这种「被别的断言顺手抓住」不能当成本条测试的功劳。

**修复：** 输入全部改成字面量（`const TEN_MIB: usize = 10 * 1024 * 1024`，并加一条 `assert_eq!(COVER_MAX_BYTES, TEN_MIB as u64)` 直接钉住数值）。标题那条同理改成字面量 80，并加 `assert_eq!(TITLE_MAX_CHARS, 80)`——常量改成 40 不会生成变异体（`const X: usize = 80` 里没有运算符可换），那是变异测试查不到的盲区，只能靠字面量断言。**重跑：27 个 → 27 抓住 / 0 存活 / 0 超时 / 0 无法变异，脚本 exit 0（全部被抓住）**，`mutants.out/log/` 的 28 份日志全部含 `Compiling moonpub`。

**防复发：** 四条。①**写测试前先问「这个期望值是从哪来的」**：只要输入或期望值引用了被测常量 / 被测函数，变异体就永远跑不到断言——这类测试会给出一个比没写测试更危险的绿。②**上限类判据必须两头夹**：只测「超了被拒」时 `>`→`>=`、`>`→`==`、`>`→`<` 会全活，因为三者都没改变「超了」那一侧的结果。③**夹具的默认取值会一次性放过一整族**：默认 plan 的 `tag` / `desc` 都有值，所以 `if !plan.tag.trim().is_empty()` 的 `delete !` 活了——反向断言（有值时必须印出来）同样必要，否则「永远不印」也能把那条测绿。④排除整函数替换时必须写清是「单测不可达」还是「等价变异」，并写死复核办法；本轮那 3 条（`upload_cover` 走 `post_form`、`submit` 走 `post_json`，都要真实凭据与网络）属于前者。

**证据：** 2026-12-13 实测：第一轮 30 个 → 15 抓住 / 15 存活（exit 1）；补 5 条测试 + 排除 3 个整函数替换后 `--list` 30 → 27（`upload_cover` / `submit` 变异体清零，同族 `*` / `>` / `!` / `==` 算子仍有 16 条未被误伤）；第二轮 27 个 → 24 抓住 / 3 存活（exit 1，三个存活全是 `10 * 1024 * 1024` 的 `*`，即上文那个自指测试）；改成字面量后第三轮 **27 个 → 27 抓住 / 0 存活 / 0 超时 / 0 无法变异，exit 0**。`src/bili/publish.rs` 测试 8 → 13 条，10 MiB 写盘约 30ms。`invariants.toml` 新增 id 42（42 条，auto 41 / manual 1）。

**可迁移的部分：** 变异体比你更清楚一个测试到底钉住了什么。补完测试还活着的变异体，指向的往往不是「测得不够多」，而是「这个测试的输入和被测对象是同一来源」。

## 2026-12-13 执行层不一定要排除：判据发生在请求之间时，打本地 mock 的端到端测试比抽纯函数更诚实

**现象：** 对 `src/bili/upload.rs` 跑变异测试（`./scripts/mutants.sh --module bili/upload --lib`，28 个变异体），第一轮不干净：**抓住 20 / 存活 5 / 超时 0 / 无法变异 3**。**我读代码时预判的 5 处缺口（`object_url` 的第三分支、`trim_end_matches('/')`、空 stem 过滤、`parts_json` 的排序、`chunk_query` 的 `encode_component`）实测全部被抓住**——预判一处都没中。真正存活的 5 个是：`Bucket::chunk_size` 的两个「整个函数体换成常量返回」（返回 1 与返回 0）、`upload` 的两个整函数替换（`Ok("xyzzy")` / `Ok("")`）、以及 `if ok != 1` 换成 `==`。

**根因：** 两类。①`chunk_size()` 是纯访问器，但它的**唯一调用方在 `upload()` 里**（`chunk_plan` 与 `vec![0_u8; …]`），而那条路径此前一个测试都没有——与前几轮「判据藏在副作用后面」同族。②`upload()` 的两条纪律（分片必须覆盖整个文件、收尾必须 `OK == 1`）都发生在**请求之间**：抽成纯函数最多管住「一片的边界怎么算」，管不了「一共发了几片、什么顺序、收尾有没有回传全部 parts」。前几轮的做法是把它按「单测不可达」写进 `exclude_re`，但这里它是可测的——`object_url()` 对 `http://` 开头的 endpoint **原样保留协议**，把 endpoint 指向本地 mock 就能跑通整条链路。

**修复：** 三条测试，**零 `exclude_re`**。一条 `chunk_size_is_the_value_preupload_returned`（期望值写死字面量）直接钉住访问器；两条打本地 mock 的端到端：成功路径断言返回值是对象 key、PUT 恰好 3 片、首片与末片的 query 参数、收尾回传全部 parts、以及**每个请求都不带 Cookie**（模块纪律），失败路径让收尾回 `{"OK":0}` 断言必须报错。mock 有一个关键设计：回完预期的 body 之后**再收最多 64 个连接并立刻关掉**，因为变异把 `chunk_size()` 换成 1 时被测代码会多发几十个 PUT，那些请求必须**立刻**失败而不是卡在 240 秒的写超时上——卡住会被记成 Timeout，等于把真缺口藏进超时里；同理这个线程不会自然结束，所以调用方**不能 `join`**，「少发请求」靠 `wait_for_requests` 的 5 秒 deadline 断言兜住。**重跑：28 个 → 25 抓住 / 0 存活 / 0 超时 / 3 无法变异，脚本 exit 0（全部被抓住）**，`mutants.out/log/` 的 29 份日志全部含 `Compiling moonpub`。

**防复发：** 四条。①**先判断判据在哪里**：判据只在一个表达式里 → 抽纯函数；判据横跨多个请求（顺序、次数、跨请求的状态）→ 打本地 mock 的端到端测试。能把整函数从 `exclude_re` 里救出来，比多一条排除诚实得多。②**读代码预判存活点不可靠**：本轮五处预判全错，正确做法是直接看 `missed.txt` 的实测行号。③**端到端夹具要同时防住两头**：多发请求必须立刻失败（否则写超时把真缺口变成 Timeout），少发请求必须在 `join` 之前断言失败（否则阻塞 `accept` 把真缺口变成 Timeout）。④注入变异验证一遍：写完测试先手动把源码改成变异后的样子、确认测试真的红、再改回——上一轮就是在这一步才发现自己写的是自指测试。

**证据：** 2026-12-13 实测：第一轮 28 个 → 20 抓住 / 5 存活 / 0 超时 / 3 无法变异（exit 1）；补 3 条测试后手动注入三个目标变异验证——`chunk_size()` 返回 1 → 3 条测试红、`ok != 1` 改 `ok == 1` → 2 条红、`upload` 返回 `Ok("xyzzy")` → 1 条红，验证后已恢复（`diff` 确认与备份一致）；**重跑 28 个 → 25 抓住 / 0 存活 / 0 超时 / 3 无法变异，exit 0**，`--list` 复核仍 28（本轮**没有新增任何 `exclude_re`**）。3 个无法变异都是 `Ok(Default::default())`（`Bucket` / `Chunk` 没有 `Default`，编译不过），不算缺口。`src/bili/upload.rs` 测试 10 → 13 条。`invariants.toml` 新增 id 43（43 条，auto 42 / manual 1）。

**可迁移的部分：** 「单测不可达」很多时候只是「还没人搭那个本地 mock」。排除一条变异体很便宜，但它把一条真缺口永久写进了配置；而一个端到端夹具能同时看住顺序、次数与跨请求的状态——那些恰好是纯函数永远看不见的东西。

## 2026-12-13 两个字段都取最坏值的夹具，会把「只放宽一侧」的变异体整个放过去

**现象：** 对 `src/bili/wbi.rs` 跑变异测试（`./scripts/mutants.sh --module bili/wbi --lib`，27 个变异体），第一轮不干净：**抓住 25 / 存活 1 / 超时 0 / 无法变异 1**。唯一存活是 `src/bili/wbi.rs:54:37: replace || with && in WbiKeys::mixin_key`，也就是 `if !self.img_key.is_ascii() || !self.sub_key.is_ascii()` 的 `||` 换成了 `&&`。**我读代码时预判了 3 处缺口（`MIXIN_KEY_ENC_TAB` 的后 32 项、`raw.len() < MIXIN_KEY_ENC_TAB.len()` 的 `<`→`<=`、这个 `||`），实测只中 1 处**：前一处根本没生成变异体（cargo-mutants 不对数组元素生成变异），`<`→`<=` 则被抓住——`sample_keys()` 拼出来的 `raw` 恰好就是 64 字节，`64 <= 64` 直接拒绝，官方向量测试就红了。`mixin_key` 一共 10 个变异体，只有 `||`→`&&` 活着。

**根因：** 既有测试 `non_ascii_keys_refuse_to_sign` 给的夹具是**两个口令都非 ASCII**。`||` 换成 `&&` 之后，这个夹具照样被拒绝，断言照绿——只有「一个坏了、另一个还是好的」这一侧没人测。这与上一轮那条「夹具的默认取值会一次性放过一整族」是同一个形状，只是方向相反：上一轮是默认值都有值、放宽了看不出来，这一轮是**两个字段都取最坏值、任一侧被放宽都看不出来**。签错口令的后果恰好是 wbi 最难查的那种：请求返回 `v_voucher`，调用方看到的是「成功但没有数据」。

**修复：** 补一条 `one_non_ascii_key_is_enough_to_refuse`，两个组合各跑一次（img 非 ASCII + sub 是 ASCII，以及反过来），断言 `mixin_key()` 与 `signed_query()` 都返回 `None`。长度是刻意凑的：非 ASCII 的 32 个汉字是 96 字节，加上 32 个 ASCII 共 128 字节 ≥ 64，所以拦住它们的**只可能是 ASCII 判据**，长度判据帮不上忙——否则这条测试可能是在测别的东西。写完先**手动注入变异验证**（把 `||` 改成 `&&`，确认这条测试真的红：15 条里 1 failed / 14 passed），再改回并用 `diff` 确认与备份一致。**重跑：27 个 → 26 抓住 / 0 存活 / 0 超时 / 1 无法变异，脚本 exit 0（全部被抓住）**；`mutants.out/missed.txt` 与 `timeout.txt` 都是 0 行，`caught.txt` 26 行，`mutants.out/log/` 的 28 份日志全部含 `Compiling moonpub`。

**防复发：** 三条。①**两个字段的合取判据，夹具必须把「只坏一个」的两种组合都测到**：只测「两个都坏」时 `||`→`&&` 必然存活，只测「一个都不坏」时 `delete !` 必然存活。②**补测试前先证明「拦它的只可能是这条判据」**：这条测试把长度凑到 128 字节就是为了排除长度判据的干扰，否则一个变异体红了也说不清是被谁拦下的。③**读代码预判存活点不可靠**（本轮 3 处只中 1 处），正确做法是直接看 `missed.txt` 的实测行号，再回头核对预判为什么落空。

**证据：** 2026-12-13 实测：第一轮 27 个 → 25 抓住 / 1 存活 / 0 超时 / 1 无法变异（exit 1）；补 1 条测试后手动注入 `||`→`&&` 验证该测试红（15 tests run: 14 passed, 1 failed），验证后已恢复（`diff -q` 确认与备份一致）；**重跑 27 个 → 26 抓住 / 0 存活 / 0 超时 / 1 无法变异，exit 0**。那 1 个无法变异是 `42:9 replace WbiKeys::from_nav_urls -> Option<Self> with Some(Default::default())`——`WbiKeys` 没有 `Default`，编译不过，不算缺口。本轮**零 `exclude_re`**（`.cargo/mutants.toml` 里一条 `wbi` 都没有，27 个变异体是完整清单）。`src/bili/wbi.rs` 测试 14 → 15 条。`invariants.toml` 新增 id 44（44 条，auto 43 / manual 1）。

**可迁移的部分：** 一个夹具把每个字段都取成最坏值，看起来最严格，其实是最盲的——它让「放宽任意一侧」都变成不可见。真正要防的不是「有没有坏」，而是「坏一个和坏两个，是不是同一条路」。

## 2026-12-13 变异测试一次就全绿时，最该做的不是收工，而是把「生成不出变异体的判据」逐条注入一遍

**现象：** 对 `src/bili/image_post.rs` 跑变异测试（`./scripts/mutants.sh --module bili/image_post --lib`，25 个变异体），**第一轮就是干净的**：抓住 23 / 存活 0 / 超时 0 / 无法变异 2，exit 0。这是这个排批里头一回「不用修」，但我没有把它当成可以收工的信号。读了源码之后我列出六处判据，25 个变异体里**一个都没有对应它们**，逐条手动注入后，**六条全部没被任何测试拦住**（21 条测试全绿）。

**根因：** cargo-mutants 的算子只覆盖它认识的那几种形状：运算符、`!`、`&&` / `||`、整函数体换成常量返回、删 match arm。**它不生成「删掉一条语句」「删掉一整条方法调用链」「改常量字面量」「改数组元素」的变异体**，而这个文件里最重要的几条判据恰好都长成那些形状：①`run` 里那句 `validate(plan)?;`（注释写明「谁调用 `run` 不该决定有没有校验」）；②`render_posted` 里 `dyn_id_str` 缺失时回退到数字 `dyn_id` 的 `or_else`；③`upload_image` 里空 `image_url` 的 `.filter(|url| !url.is_empty())`；④`render_posted` 里空 id 的 `.filter(|id| !id.is_empty())`；⑤`TEXT_MAX_CHARS = 2000`（无运算符可换）；⑥`IMAGE_EXTENSIONS` 里的 `jpeg`。另外 ③ ④ 的变异体只有 `delete !`（变成「只留空的」），那个方向被正常路径抓住了，**而真正危险的方向是整条过滤器被删掉**。

**修复：** 补 5 条测试、改 2 条，测试 21 → 26 条，然后**把六个变异逐个回注一遍**，确认每一条都是被**对应的那条**测试抓住的：`run_refuses_an_invalid_plan_before_sending_anything`（校验没过之前一个请求都不能发；夹具用「正文空白 + 一张真图」而不是「0 张图」，因为 0 张图时无论如何都传不了图，测不出「先传图再发现参数不对」）、`an_empty_image_url_is_refused_before_posting`、`posted_output_falls_back_to_the_numeric_id`、`posted_output_omits_the_url_when_the_id_is_empty`、`validate_accepts_the_jpeg_spelling`，以及把两条正文上限测试的输入从 `TEXT_MAX_CHARS` 改成字面量并加 `assert_eq!(TEXT_MAX_CHARS, 2000)` 与 `contains("caps it at 2000")`。回注结果：A / B / C / D / F 各 1 条红，E 两条红。**重跑变异测试仍是 25 个 → 23 抓住 / 0 存活 / 0 超时 / 2 无法变异，exit 0**，`mutants.out/log/` 的 26 份日志全部含 `Compiling moonpub`。

**防复发：** 四条。①**「一次就全绿」比「有存活」更需要解释**：存活变异体至少指出了位置，全绿只说明「算子覆盖到的地方都有人管」，而算子覆盖不到的地方是静默的。②**变异测试的盲区是固定的四类**，拿到全绿之后应当对照源码逐条列：删语句、删方法调用链、常量字面量、数组元素 / 表元素。③**注入时必须写「删除」而不是「改错」**：改错往往会被同一行的另一个断言顺手抓住，删除才能证明「没有任何测试依赖它」。④**注入后要确认测试真的跑到了**：本轮我第一次注入 `render_posted` 的空 id 过滤时把结尾分号一起删了，编译不过——那一次等于没测到；改成保留分号之后才是真结论。

**证据：** 2026-12-13 实测：第一轮 25 个 → 23 抓住 / 0 存活 / 0 超时 / 2 无法变异（exit 0）；六次注入（删 `validate(plan)?;`、删 `or_else` 数字回退、删 `.filter(|url| !url.is_empty())`、删 `.filter(|id| !id.is_empty())`、`TEXT_MAX_CHARS` 2000→1999、`IMAGE_EXTENSIONS` 去 `jpeg`）在 21 条测试下**全部全绿**；补 5 条、改 2 条之后回注，A / B / C / D / F 各 1 条红、E 2 条红，且每条都是被为它写的那条测试抓住的；重跑仍为 25 个 → 23 抓住 / 0 存活 / 0 超时 / 2 无法变异，exit 0。两个无法变异是 `inspect_image` / `upload_image` 的 `Ok(Default::default())`（`ImageInfo` / `UploadedPic` 没有 `Default`）。本轮**零 `exclude_re`**（`.cargo/mutants.toml` 里唯一一处 `image_post` 是注释）。`invariants.toml` 新增 id 45（45 条，auto 44 / manual 1）。

**可迁移的部分：** 变异测试的绿，是「它认识的那几种改法都有人管」的绿——而一个判据能不能被改坏，不取决于它有多重要，取决于它长成算子认不认识的样子。删掉一条语句比改错一个运算符危险得多，因为没有人会为前者多写一行代码。

## 2026-12-13 变异体超时不一定是被测代码太慢：它也可能根本不会返回，而「等价变异」这个抽屉装不下它

**现象：** 对 `src/bili/md5.rs` 跑变异测试（`./scripts/mutants.sh --module bili/md5`，57 个变异体），第一轮不干净：**抓住 54 / 存活 2 / 超时 1 / 无法变异 0**。两个存活是 `118:31 replace | with ^ in md5` 与 `119:31 replace | with ^ in md5`；超时是 `104:25 replace % with + in md5`。按纪律打开 `outcomes.json` 里的 `log_path`（那条日志叫 `src__bili__md5.rs_line_104_col_25_001.log`——同一位置有两个变异体，自己按行列拼名字会读到 `%→/` 那条的日志），看到的是：md5 的 3 条测试在 121 秒被 SIGTERM、一条都没跑完，另外 12 个无关测试失败，其中包括 `client.rs` 那条「等了 5s 也没等到请求」的期限断言。

**根因：** 三条各是各的。①两个存活是**等价变异**：`F = (b & c) | (!b & d)` 里 `(b & c)` 只在 b=1 的位上为 1、`(!b & d)` 只在 b=0 的位上为 1，两个操作数按位不相交；对不相交的两段位 OR 与 XOR 恒等（每一位最多只有一个操作数为 1，此时两者都得 1；都为 0 时两者都得 0）。`G = (d & b) | (!d & c)` 同理，只是分界位从 b 换成了 d。②超时既不是等价变异也不是「单测不可达」，是第三种情况：`while message.len() % 64 != 56` 换成 `message.len() + 64 != 56` 之后恒真，填充循环永不退出并持续 `push(0)`，函数**永不返回**——没有任何可断言的中间状态，任何测试都只会挂到超时；内存被吃满还连累了 12 个无关测试。③顺手还验出一个更隐蔽的缺口：注入一个只影响长度 ≡ 55 (mod 64) 的填充错误（恰好已经 ≡ 56 时多补一个 0），**4 条测试全绿**。因为 `padding_boundaries_do_not_shift_the_digest` 原先只断言「32 个十六进制字符」，而 RFC 向量的输入长度是 0 / 1 / 3 / 14 / 26 / 62 / 80，没有一个 ≡ 55 (mod 64)——偏偏 55 与 119 正是这条测试要守的边界。

**修复：** ③改成钉摘要值：55 / 56 / 63 / 64 / 65 / 119 / 120 七个长度各钉一个期望摘要，`utf8_input_is_hashed_bytewise` 也从「长度为 32 且不等于 514」改成钉 `6662beb70caf55e76156f338703c1f1d`。**期望值不是从被测实现抄回来的**：先用 macOS `md5 -q` 与 `openssl md5` 两个独立实现算同一批输入，八条逐条互相比对一致之后才写进测试。回注那个填充错误，`padding_boundaries_do_not_shift_the_digest` 在 `len 55` 处立刻红（`6a48c1db…` ≠ `04364420…`），恢复后 `diff -q` 确认与备份一致。①②写进 `.cargo/mutants.toml`：两条等价变异附证明方式，一条死循环附实测证据并**明确写「不是等价变异」**；`--list` 复核 57 → 54，同坐标的兄弟变异体（`%→/`、两处 `|→&`）都还在。**重跑：54 个 → 54 抓住 / 0 存活 / 0 超时 / 0 无法变异，脚本 exit 0**，`mutants.out/log/` 的 55 份日志全部含 `Compiling moonpub`（54 个变异体 + 1 条基线）。

**防复发：** 四条。①**「等价变异」这个抽屉装不下所有非缺口**：至少还有「单测不可达」（前几轮）与「变异后永不返回」两类；后者必须单独记，写成等价变异等于把一条真实的失败模式说成不存在。②**判超时先看日志里测试有没有跑完**：一条都没跑完、还连累无关测试一起失败，是变异体把机器拖死了，不是这条测试太慢。③**哈希 / 编码类的测试必须钉值，不能只钉格式**：「32 个十六进制字符」这种断言在摘要算错时照样绿；钉值时用独立实现取答案，两个实现互相比对一致再写。④**填充 / 分块类逻辑要按余数挑边界**：只按「长度接近边界」选用例会漏掉特定余数类，本轮漏掉的正是 ≡ 55 (mod 64)。

**证据：** 2026-12-13 实测：第一轮 57 个 → 54 抓住 / 2 存活 / 1 超时 / 0 无法变异（exit 1）。等价变异的证明是 1 位穷举（8 种组合，完整——按位运算下 32 位相等等价于每一位相等）加 32 位随机 20 万组 0 差异；对照第 121 行 `H = c ^ (b | !d)` 的 `|→^` 有 199973/200000 组不同，且实测被抓住，所以不能把三个 `|` 一起排掉。注入长度 ≡ 55 (mod 64) 的填充错误后 4 条测试全绿（缺口成立），改成钉摘要值后回注该错误 1 条红；`--list` 57 → 54；**重跑 54 个 → 54 抓住 / 0 存活 / 0 超时 / 0 无法变异，exit 0**。`src/bili/md5.rs` 测试仍是 4 条（改 2 条）。`invariants.toml` 新增 id 46（46 条，auto 45 / manual 1）。**诚实边界**：`distinct_lengths_give_distinct_digests` 仍是弱断言（只断言互不相等），注入时照样绿——它现在由 `padding_boundaries_do_not_shift_the_digest` 间接覆盖（55 / 56 / 64 都在那七个钉了值的长度里），本轮没再动它。

**可迁移的部分：** 一个变异体不红，有四种完全不同的理由：它不改变行为、它测不到、它改完就停不下来、以及没有人为那个形状写过断言。前三种可以写进配置，第四种不能——而只有把第四种认出来，这一块才算真的收口。

## 2026-12-13 存活 25 个里有 19 个只是没人写测试：判据藏在读环境变量与写文件的胶水里

**现象：** 对 `src/bili/login.rs` 跑变异测试（`./scripts/mutants.sh --module bili/login`，34 个变异体），第一轮很不干净：**抓住 7 / 存活 25 / 超时 0 / 无法变异 2**。25 个存活里 19 个落在可测的函数上：`login_wait_secs`（5）、`bili_dir`（1）、`bili_session_file`（1）、`is_bili_cookie`（2）、`cookie_header_from_cookies`（3）、`session_header_from_json`（3）、`saved_session_header`（3）、`write_private`（1）；另 6 个在浏览器层（`login` ×2、`login_async` ×2、`login_async` 内部算子 ×2）。2 个无法变异是 `221:35 +→*`（`Instant * Duration` 不存在）与 `224:13 &&→||`（let chain 只支持 `&&`）。

**根因：** 这个模块的判据**全部**是对的，但它们都写在读环境变量、读文件、写文件、建浏览器的胶水函数里，而测试只 import 了 `header_from_pairs` 与 `is_bili_domain` 两个纯函数——其余 8 个函数零调用。最典型的两个：`cookie_header_from_cookies` 的域过滤（`bilibili.com.evil.example` 的 cookie 混进来就是拿别人的账号发内容）完全没有测试；`write_private` 的 `chmod 600` 也没有（session 文件里是整条登录态，0644 等于交给同机其它用户）。另外三条是 cargo-mutants **生成不出变异体**的地方，我逐条注入后 **5 条测试全绿**：`trim_matches('.')` 换成 `trim_start_matches('.')`（域尾点 `bilibili.com.` 不认了）、删掉 `to_ascii_lowercase()`（大写域不认了）、删掉 `set_permissions` 那一整条（权限停在 umask 的 0644）。三者都是「看起来登录了、其实没有」或「凭据交给了别人」这种最难查的形状。

**修复：** 先把判据从胶水里抽出来（+31/-10）：`parse_wait_secs(Option<&str>)`、`profile_dir_under(&str)`、`session_file_under(&str)`、`session_header_from_path(&Path)`，环境层与浏览器层只留转发。抽的理由不是「好看」：在测试里改 `HOME` / `MOONPUB_BILI_LOGIN_TIMEOUT_SECS` 会污染同一进程里的其它测试（`cargo test` 并行时尤甚，而 edition 2024 下 `env::set_var` 还是 `unsafe`）。再补 7 条测试（5 → 12）：CDP `Cookie` 用它自带的 builder 造（必填字段逐个给齐），临时文件测 `session_header_from_path` 与 `write_private`。写完**回注四个变异**：A / B / C / D 各 1 条红，且都是被为它写的那条抓住的（C 的失败信息是「权限必须是 0600，实际 644」）。最后加 4 条 `exclude_re` 覆盖 13 个变异体（环境层 1 条正则、浏览器层 1 条正则、2 条钉死坐标），`--list` 复核 **41 → 28**。**重跑：28 个 → 26 抓住 / 0 存活 / 0 超时 / 2 无法变异，脚本 exit 0**，`mutants.out/log/` 的 29 份日志全部含 `Compiling moonpub`。

**防复发：** 五条。①**「函数没人调用」比「断言不够强」更常见**：先看 `use super::{...}` 里 import 了几个函数，剩下的就是零覆盖区；本轮 25 个存活里 19 个属于这一类。②**抽纯函数时把理由写成约束而不是偏好**：「测试里改进程环境变量会污染同进程其它测试」是可以被反驳的，改成可注入接口之后这 7 条排除就该删。③**写入凭据的函数必须断言权限，不能只断言内容**：内容对而权限是 0644，测试照样绿。④**变异测试管不到的方法调用（`trim_*` / `to_*_case` / `filter` / `set_permissions`）要单独注入一遍**：这三条本轮全绿，说明「有测试覆盖这一行」不等于「这一行写错了会红」。⑤**守卫不能整个被条件编译掉**：`#[cfg(unix)]` 写在 `fn` 上方时，`check-invariants` 会把它判成「永不运行」（符号还在、断言一次都不跑）——条件编译只该包住真正平台相关的那一条断言，测试本身要在每个平台都跑。

**证据：** 2026-12-13 实测：第一轮 34 个 → 7 抓住 / 25 存活 / 0 超时 / 2 无法变异（exit 1）；三条盲区注入后 5 条测试全绿（缺口成立）；抽纯函数 + 补 7 条测试后回注 A（`trim_start_matches`）/ B（删 `to_ascii_lowercase`）/ C（删 `set_permissions`）/ D（整条域过滤删掉），各 1 条红，分别被 `domains_tolerate_both_dots_and_any_case`（A、B）、`write_private_keeps_the_file_owner_only`（C）、`cookies_from_other_domains_never_reach_the_header`（D）抓住，验证后已恢复（`diff -q` 确认与备份一致）；`--list` 41 → 28；**重跑 28 个 → 26 抓住 / 0 存活 / 0 超时 / 2 无法变异，exit 0**。`src/bili/login.rs` 测试 5 → 12 条。`invariants.toml` 新增 id 47（47 条，auto 46 / manual 1）——登记时 `check-invariants` 先红了一次：守卫 `write_private_keeps_the_file_owner_only` 整个被 `#[cfg(unix)]` 注解成「永不运行」，于是把 `#[cfg(unix)]` 从 `fn` 上方移进函数体、只包住权限那一条断言（内容与「写失败必须报错」两条在哪个平台都该有人管）。改完重新回注 C 仍红（同一句「权限必须是 0600，实际 644」），恢复后 `diff -q` 确认一致，并**为此重跑了一遍变异测试复核：仍是 28 个 → 26 抓住 / 0 存活 / 0 超时 / 2 无法变异，exit 0**（`missed.txt` / `timeout.txt` 0 行、`caught.txt` 26 行、29 份日志全部含 `Compiling moonpub`）。**诚实边界**：13 条 `exclude_re` 是「单测不可达」**不是**等价变异；其中环境层那 7 个是**选择**而非物理不可达（把环境读取做成可注入接口后就能测），浏览器层那 6 个要真拉 Chrome，AGENTS.md 写明不要用单测假装覆盖。`login_async` 里的超时判定、轮询间隔、`mid` 报出都没有单测，只有抽出来的判据有；`header_from_pairs` 同名取最后一个的语义既没文档化也没测试钉住，本轮未动；没有真实 B 站登录验证；`write_private` 的 0600 那一条断言仍只在 unix 下跑（测试本身现在各平台都跑）。

**可迁移的部分：** 判据写得对不对，和它能不能被测，是两件事。胶水函数里的正确判据，在测试眼里就是一行没人调用的代码——而一行没人调用的代码，跟一行写错的代码，在变异测试里长得一模一样。

## 2026-12-13 第一轮全绿的 6 个变异体之外，有一份手抄的护栏文案：改坏它没有任何测试会红

**现象：** 对 `src/bili/mod.rs` 跑变异测试（`./scripts/mutants.sh --module bili/mod`，6 个变异体），**第一轮就是干净的**：抓住 6 / 存活 0 / 超时 0 / 无法变异 0，exit 0。但这个文件只有 115 行、6 个变异体全是「整个函数体换成常量返回」——`matches!` 里的 `|` 与 `label()` 的四个字面量都不生成变异体，所以「全绿」只说明算子能改到的地方有人管。我把变异测试管不到的判据逐条注入（8 条），**三条逃过全部 200 条 bili 测试**。

**根因：** 三条盲区是三种形状。①**文案只测了一半**：`write_risks_advertise_dry_run` 断言「`Mutating` 必须含 dry-run、`PublicRead` / `PrivateRead` 不得含」，却没断言 `Session` 不得含 dry-run——给它的文案加上 `(dry-run by default)` 全绿；同理「`Session` 必须含 browser」的反面（`PublicRead` 声称 opens a browser）也没人管。`risk:` 行是操作者在 `--execute` 之前唯一能看到的提示，声称「默认不执行」会让本该小心的命令变得随意，声称「什么都不碰」会让人以为它真的什么都不碰。②**同一份文案有两份**：`src/bili/mod.rs` 的 `label()` 注释写明「写进每条输出的 `risk:` 行，**别另抄一份**」，而 `src/bili/publish.rs:165` 的 `render_plan` 里手抄了 `mutating: changes platform state (dry-run by default)`——去掉它的 `(dry-run by default)` 之后全部测试仍然绿，因为没有任何测试断言那一行的内容。③**跨文件才是真缺口**：这份手抄不在 mod.rs 里，mod.rs 的守卫天然看不到它；只有把「文案只有一份」写成扫源码的守卫才抓得住。

**修复：** `publish.rs` 改用 `out.push_str(&format!("risk: {}\n", Risk::Mutating.label()))`（并补 `use super::Risk;`），输出逐字节不变；`write_risks_advertise_dry_run` 改成双向对称的表驱动断言（每个变体一行：必须含哪些词、不得含哪些词；期望值写死字面量，不用 `mutates()` 推，否则自指）；新增 `risk_labels_are_never_copied_into_the_submodules`——扫 `src/bili/*.rs`（除 `mod.rs`），断言任何子模块里都不出现四条 label 的字面量，并断言至少扫到 10 个文件（目录读空了就等于没守卫）。写完**回注 I6 / I7 / I8**：各 1 条红，分别被 `write_risks_advertise_dry_run`（I6、I7）与 `risk_labels_are_never_copied_into_the_submodules`（I8）抓住，恢复后 `diff -q` 确认与备份一致。

**防复发：** 四条。①**「变异测试全绿」只覆盖算子能改到的地方**：文件小、变异体少时，先读码列出「生成不出变异体的判据」再逐条注入，本轮 8 条里 3 条逃过。②**判据要双向钉**：只断言「必须说什么」不钉「不得说什么」，反方向的变异体全活；文案尤其如此。③**「别另抄一份」要写成机器守卫**：注释拦不住手抄，扫源码的测试才能；守卫要自带「至少扫到 N 个文件」的断言，否则目录读空就静默通过。④**跨文件的护栏要跨文件看**：本轮三条盲区里最严重的一条根本不在被测文件里。

**证据：** 2026-12-13 实测：mod.rs 第一轮 6 个 → 6 抓住 / 0 存活 / 0 超时 / 0 无法变异（exit 0）；8 条注入里 I1（`requires_login` 删 `PrivateRead`）被 `cli.rs` 的 `risk_levels_match_the_subcommands` 抓住、I2（加 `Session`）被 `login_is_a_session_risk_and_takes_no_arguments` 抓住、I3（`mutates` 加 `PrivateRead`）被 `only_write_risks_mutate_and_require_login` 抓住、I4 / I5 被 `write_risks_advertise_dry_run` 抓住，**I6 / I7 / I8 全绿**；修复后回注这三条各 1 条红且归属正确。**重跑：mod.rs 6 个 → 6 抓住；publish.rs 27 个 → 27 抓住 / 0 存活 / 0 超时 / 0 无法变异，脚本 exit 0**（`missed.txt` / `timeout.txt` / `unviable.txt` 均 0 行，`caught.txt` 27 行，`mutants.out/log/` 28 份日志全部含 `Compiling moonpub`）。mod.rs 测试 2 → 3 条，`invariants.toml` 新增 id 48（48 条，auto 47 / manual 1）。**诚实边界**：扫描守卫只抓「字面量全文手抄」，改写过的副本（如只抄一半）它看不到；`label()` 的具体措辞没人钉，只有 `dry-run` / `browser` 两个关键词被钉；mod.rs 的 6 个变异体全是整函数替换（这个文件除了 `matches!` 与字面量几乎没有运算符），`matches!` 里的 `|` 不生成变异体；`Risk` 分级与 `cli.rs` 的 `risk_of` 映射是两份数据，mod.rs 只管枚举语义，不保证每条子命令都映射到了正确的 Risk（那靠 `risk_levels_match_the_subcommands`，I1 / I2 实测由它抓住）；`publish.rs` 的 3 个整函数替换仍在 `exclude_re`（单测不可达），本轮未动；没有真实 B 站发布验证。**未提交、未 push**。

**可迁移的部分：** 护栏最脆弱的地方往往不在它自己的文件里。一份手抄的副本，和它本该一模一样的原文，会在没人注意的那天各走各的路。

## 2026-12-13 两个超时不是缺口：测试自己会挂住时，「超时」这一栏永远分不清真缺口和写坏的夹具

**现象：** 对 `src/http_client.rs` 跑变异测试（`./scripts/mutants.sh --module http_client`，59 个变异体），第一轮不干净：**抓住 40 / 存活 12 / 超时 2 / 无法变异 5**。2 个超时是 `214:30` 的 `+→-` 与 `+→*`；按 `outcomes.json` 的 `log_path` 打开那两条自己的日志，看到的是 9 条 scrub 测试被 SIGTERM、一条都没跑完——不是「测试太慢」，是**函数永不返回**。

**根因：** 三类。①**超时可能是测试自己写坏的**：`scrub_secret_query_values` 用 `&rest[pos + 1..]` 推进循环，`+` 换成 `*` / `-` 时 tail 不比 rest 短，循环永不退出并持续吃内存；而夹具那边，读超时被变异掉之后 `call()` 同样永不返回，末尾的 `join()` 又是无界的——两条死路叠在一起，工具只能记 Timeout。Timeout 是变异测试里最没有信息量的一栏：它分不清「真缺口」「变异体停不下来」和「测试自己会挂住」。②**6 个存活只是没人调用**：`error_status_and_body`（把 ureq 错误拆成状态码 + 响应体；调用点要的是体里的业务码，B 站限流 `code: 601` 只出现在体里）**从没被任何测试调用**，6 个整函数替换全活。③**判据只钉了一半**：`error_text` 的测试只断言「不含凭据」，换成常量 `xyzzy` 照样绿；`scrub_url_userinfo` 的 authority 边界 `||→&&` 之后现有用例输出逐字节相同（`find('@')` 取第一个、`@` 之后原样保留），`body_preview` 的 BOM `||→&&` 与 `>` 换 `>=`（恰好等于上限）同理——夹具取值让「放宽的那一侧」根本不可见；`debug_proxy` 的 `eprintln!` 则在单测里抓不住。

**修复：** 四条。①夹具改成「请求跑子线程、主线程只等 `recv_timeout(3s)`」：上限到了是**断言失败**（`panic!("read timeout did not fire: 3s 内既没有响应也没有错误")`）而不是挂住；server 线程也设 5 秒读超时，末尾的 `join` 改成带期限轮询（`is_finished()`），超时放弃——线程随进程退出被带走。②`scrub_secret_query_values` 改用 `split_at` 推进（`let (head, from_sep) = rest.split_at(pos); let (sep, tail) = from_sep.split_at(1);`），推进长度不再依赖算术表达式，两个死循环变异体随之消失。③`debug_proxy` 抽成纯函数 `debug_proxy_line(url, proxy_url) -> Option<String>`（调用点只负责 `eprintln!`），并把 `MOONPUB_DEBUG_PROXY` 加进 `PROXY_ENV_KEYS` 一起串行化 + 恢复。④测试 14 → 19 条：新增 `error_status_and_body_keeps_the_status_and_the_body`（本地 server 回 400 + `{"code":601,...}`，再打关闭端口）、`debug_proxy_line_only_fires_when_asked_and_never_leaks_the_query`、`debug_proxy_line_stays_quiet_unless_the_switch_is_exactly_one`、`agent_direct_ignores_the_proxy_environment`，并给 `error_text` 补正向断言（种类 + 底层原因）、给 `scrub_url_userinfo` 补 `path@host` 用例、给 `body_preview` 补 BOM 与 `count == max` 两条。另外注入 I4（`agent_direct` 整函数替换）发现它**全绿**——只有 `agent_for_with` 那条路被钉，于是把夹具抽成 `assert_stalled_server_trips(build)` helper，两条测试各走一条路。

**防复发：** 四条。①**测试不能有「等不到就挂住」的路径**：凡是要等外部世界的夹具，都要有一个上限，并且上限到了必须是断言失败——挂住会把真缺口记成 Timeout，等于把结论藏起来。②**循环的步长别写成算术表达式**：`&rest[pos + 1..]` 看着无害，换成 `pos` / `pos - 1` 就是死循环；`split_at` 这类「按位置切两段」的写法让推进长度不经过运算。③**判据要双向钉**：只断言「不得说什么」，换成任意非空常量照样绿。④**`eprintln!` 抓不住就抽纯函数**：日志那一行是操作者排查「请求到底走没走代理」的唯一线索，判据必须可测。

**证据：** 2026-12-13 实测：第一轮 59 个 → 40 抓住 / 12 存活 / 2 超时 / 5 无法变异（exit 1）；修复后把 12 个目标变异逐条回注，**J1-J8 各 1 条红且归属正确，J9（`split_at` 改回 `&rest[pos + 1..]`）绿 = 等价回验通过**，`src/http_client.rs restored: true`；`--list` 复核仍 59（消失 `scrub_secret_query_values` 的两个死循环与 `debug_proxy` 整函数替换，新增 `debug_proxy_line` 整函数替换 ×3）；**重跑 59 个 → 54 抓住 / 0 存活 / 0 超时 / 5 无法变异，脚本 exit 0**（`missed.txt` / `timeout.txt` 0 行、`caught.txt` 54 行、`mutants.out/log/` 60 份日志全部含 `Compiling moonpub`）。`src/http_client.rs` 测试 14 → 19 条。`invariants.toml` 新增 id 49（49 条，auto 48 / manual 1）。**诚实边界**：5 个无法变异是 `Default::default()` 对没有 `Default` 的 `AgentBuilder` / `Agent` **编译不过**，不是缺口——注入验证用的 `Agent::new()` 写法能编译、结论有效，但 `agent_direct_also_trips_the_read_timeout` 并**没有**把任何变异体从存活变成抓住，它补的是注入发现的盲区；`eprintln!` 那一行本身仍无测试会红（被钉住的只是判据）；`error_status_and_body` 只覆盖 400 + 业务体与关闭端口两条路径；`body_preview` / `scrub_url_userinfo` 只补了让变异体可见的那几个输入，不是穷举；本文件零 `exclude_re`；没有真实微信 / B 站发布验证。

**可迁移的部分：** 「超时」在变异测试里不是结论，是一团雾——里面可能藏着一条真缺口、一个停不下来的变异体，或者一个自己会挂住的夹具。只有把夹具改成「到点必红」，这团雾才会散成三行可以分别处理的记录。

## 2026-12-14 六个超时不是「测试太慢」：手推索引的循环会养出永不返回的变异体，改写法比加 exclude 诚实

**现象：** `src/copy_risk.rs` 的变异测试跑过三轮：首轮 65 个变异体 → 53 抓住 / 5 存活 / 5 超时 / 2 无法变异；补完测试后的第三轮是 64 个 → 56 抓住 / **0 存活** / **6 超时** / 2 无法变异，脚本仍然 exit 1。存活已经是 0 了，超时却一个不少——那 6 条全在两处手写的索引推进上（`scan_line` 的 `let idx = from + rel; from = idx + word.len();` 与 `scan_numeric` prefix 分支的同款）。

**根因：** `+` 换成 `*` / `-` 之后索引不再单调前进，循环永不退出、函数永不返回：这是「变异后永不返回」那一类——既不是等价变异（行为确实变了），也不是单测不可达（它本来就在单测的射程里），只是没有任何可断言的中间状态。当时的结论写成「cargo-mutants 记 timeout 不记 missed，不阻塞门禁」，但脚本把 timeout 算进失败，所以这个模块的门禁一直是红的，只是没人再跑。与 md5 的填充循环、`http_client` 的 `&rest[pos + 1..]` 是同一族：**手推的推进量一旦写成算术表达式，就同时养出死循环变异体**。

**修复：** 改写法而不是加 exclude。两处都换成 `match_indices`（不重叠匹配、按字节位置给出，与原来的 `from = idx + word.len()` 逐字节等价），推进量不再经过任何算术表达式；`scan_numeric` 里留下的 `idx + matched.len()` 算的是**起始位置**而不是推进量，改坏了只会算出错误的偏移（可被测试抓住），不会挂住。注入验证：K1 / K2 把新写法改回旧写法后全部测试仍绿（等价回验，证明重写没有改变行为）；K3 / K4（`idx - matched.len()` / `idx * matched.len()`）各由 `numeric_rules_need_digits` 与 `numeric_rules_need_their_suffix` 抓住，`src/copy_risk.rs restored: true`。`--list` 复核 64 → 58（消失 8 个死循环算子、新增 2 个值错误算子）。

**防复发：** 四条。①**超时先问「它是不是根本不返回」**：打开那条自己的日志，目标测试一条都没跑完、还连累无关测试失败，就是被拖死，不是这条测试太慢。②**「不阻塞门禁」是假结论**：脚本把 timeout 算进失败，写下这句话等于把一条红灯记成绿灯——要么改实现让变异体可抓，要么写 exclude 并注明它属于第三类。③**手推索引推进是变异测试的噪音源**：能用 `match_indices` / `char_indices` / `split_at` 这类声明式写法就别手推 `from`，死循环与等价变异会一起消失。④**改写法之后要做等价回验**：把新写法改回旧写法确认全部测试仍绿，否则「更干净的写法」可能悄悄改了行为。

**证据：** 2026-12-14 实测：改写前 64 个变异体 → 56 抓住 / 0 存活 / 6 超时 / 2 无法变异（exit 1）；改写后 `--list` 为 58 个，**重跑 58 个 → 56 抓住 / 0 存活 / 0 超时 / 2 无法变异，脚本 exit 0**，这是该模块第一次 exit 0（`missed.txt` / `timeout.txt` 均 0 行、`caught.txt` 56 行、`mutants.out/log/` 59 份日志全部含 `Compiling moonpub`）。`src/copy_risk.rs` 测试条数不变（22 条）。`invariants.toml` 新增 id 50（50 条，auto 49 / manual 1）。**诚实边界**：2 个无法变异是 `Hit` 没有 `Default`（`vec![Box::leak(Box::new(Default::default()))]` 编译不过），不算缺口；等价回验只覆盖这两处重写；本轮没有动 `mask_html_comment` 那条既有的 `exclude_re`；跑的是 `--lib` 快速档（不跑集成测试）；没有真实发布验证。

**可迁移的部分：** 一句「不阻塞门禁」可以把一条红灯写成绿灯，代价是它会在下一次有人跑这个模块时原样回来。手推的循环不会自己变好，但换一种写法，那族噪音就再也不会长出来。

## 2026-12-14 squash 把改动送进了 main，却把提交留在了图外：`git status` 于是永远说「还没合」

**现象：** #372 以 squash 合进 main（`36e15df`），`git diff origin/main codex/land-bili-http-gates` 为空——内容逐字节等价，这一点当场验过。紧接着 `git merge-base --is-ancestor 2e3f6f4 origin/main` 返回非 0：源分支 `codex/bili-image-post-metadata` 显示「领先 7 个提交」，而那 7 个提交的内容全部随 `36e15df` 在 main 里。同一条命令扫下去不是孤例：`codex/land-bili-http-gates` 领先 11、`fix/evidence-commit-bound` 领先 9、`docs/release-0451-smoke` 领先 1，只有已经快进过的 `codex/syndicate-cards-png` 是 0。`git cherry origin/main HEAD` 又把错觉放大一层：它给出 `- 5ba58fc` 和 6 个 `+`，读起来像「6 个提交没合」。

**根因：** squash 把 N 个提交压成 1 个新提交，父提交是 base，所以**祖先链**不进入 main，只有**内容**进入。而 git 判断「是否已合并」用的两个工具都只看提交：`merge-base --is-ancestor` 看可达性，对 squash 恒为假；`git cherry` 比的是单个提交的 patch-id 与上游**每个**提交的 patch-id，squash 那份合并 patch 对不上任何一条，于是也报 `+`。它们在如实回答一个错误的问题——「这些提交在 main 里吗」。正确答案是「这些改动在 main 里，这些提交不在」。

**修复（本轮据此定的落地方式）：** 后续要落 `src/render.rs` 那轮变异收口（工作树里 +310/−48）时，**从 main 切新分支**只搬增量，不继续从 `codex/bili-image-post-metadata@2e3f6f4` 开 PR。后者一旦以 merge 方式落地，那 7 个提交就真成了 main 的祖先，release-please 扫「自上一个 tag 以来的提交」时会把已经发过的内容再列一遍——正是 0.4.52 段里 `radar velocity` 带着 `3de37c7` / `fc670ea` 两个 sha 列了两遍的那个形状。

**防复发：**

- 判「一个分支的东西进没进 main」不能用提交数（squash 工作流里它恒不为 0）。三条可用判据：内容 `git diff --stat origin/main <branch>` 为空、`gh pr view <n> --json state,mergeCommit` 为 MERGED、或 `git branch --contains <该分支上某个已知落地的改动>`。选哪条取决于想知道「内容」还是「图」，但要先说清问的是哪个。
- 不要为了让计数好看而 `git merge --no-ff origin/main` 去「对齐」旧分支：那只会把这批提交真正带进 main 的图，把形状问题变成事实问题。
- 本仓库有一道闸确实抓重列：`scripts/release-pr-check.sh` 的 C4 判据（报「段里有 N 条提交在 `<prev_ref>` 之前就发过，changelog 在重列历史」）。但它只在**发版 PR** 上跑，离真正的错误决定（从旧分支开 PR）隔了一整轮，触发时 changelog 已经写坏了。闸门是兜底，不是替代切分支时的判断。

**证据：** 2026-12-14 实测：`git merge-base --is-ancestor 2e3f6f4 origin/main` 退出码非 0；`git rev-list --count origin/main..codex/bili-image-post-metadata` = 7；`git diff --stat origin/main codex/land-bili-http-gates` 为空（0 行）；`git cherry origin/main HEAD` = `- 5ba58fc` + 6 个 `+`；CHANGELOG 0.4.52 段内 `radar velocity` 两次（`3de37c7` / `fc670ea`）；`scripts/release-pr-check.sh`（main 版 695 行）第 87 行注释与第 173 行输出即 C4。

**边界：** 这条描述的是 squash 工作流的固有形状，不是缺陷报告，也不构成「应改用 merge commit」的建议——本仓库选 squash 正是为了压掉重列，两者是同一枚硬币的两面。它也没有覆盖「内容真的没进 main」的情况：本轮主工作区里确实另有一批 main 装不下的东西（`src/render.rs` 296 行本地独有），那要靠上面的内容判据去分，不能靠提交数。

**可迁移的部分：** 工具不会问错问题，是人把它的回答搬到了另一个问题上。「有多少提交没合并」和「有多少改动没生效」在快进合并里是同一个数，在 squash 工作流里从此再也没有关系。

## 2026-12-14 变异测试脚本把「被打断」读成「全部被抓住」：完整性核对的两个数必须来自不同阶段

**现象：** `./scripts/mutants.sh`（7 个变异体）一轮在 Build 阶段被打断，`target/mutants-run2.log` 里有 `ERROR worker thread … err=interrupted phase=Build`×4 和 `Error: interrupted`，脚本却打印「抓住 0 / 存活 0 / 超时 0 / 无法变异 0」和「全部被抓住。」并以退出码 0 结束。第二轮（13:47 起，本机 load 65→122，另一个 worktree 的 cargo-mutants 同时在跑）留下同一形状的残留：`mutants.out/` 存在，`caught.txt` 1 行 / `unviable.txt` 1 行 / `missed.txt` 与 `timeout.txt` 各 0 字节，`mutants.json` 里 7 个计划条目（225 行），而 `outcomes.json` 写 `"total_mutants": 2`。计划 7、结论 2，脚本依然报「全部被抓住」。

**根因：** 三道守卫各只覆盖了一半。① `[ ! -d mutants.out ]` 判的是目录存在——cargo-mutants 开跑就建目录并创建四个 .txt，中断时目录在、文件在、内容空。② `count()` 把「文件不存在」和「文件存在但为空」都返回 0，两者不可区分。③ `tool_status=$?` 取出来之后**从头到尾没用过**。更深一层：脚本注释写着「文件才是契约」，但契约只说明结论写在哪，没说明结论是否齐全；完整性只能靠「结论数 == 计划数」证明。而计划数还不能从结论文件里取——`outcomes.json` 的 `total_mutants` 实测就是已记录条数（中断那轮它等于 2，与结论数自洽），拿它当计划数比，任何中断都永远绿，修上去的门禁会变成一个永不发作的装饰品。

**修复：** 补两层核对。①**完成度**：结论数取四个 .txt 行数之和（实测一轮完整跑里 48+0+0+1 = 49，与计划严格相等），计划数取 `mutants.out/mutants.json` 的条目数（开跑前写的清单，跟 `--shard` 走），取不到才退回 `--list` 的计数；`outcomes.json` 不存在或结论数 < 计划数 → `exit 6`。②**退出码**：`tool_status != 0` 且无存活无超时 → 这个非 0 不是「测试不够」而是工具自己崩了 → `exit 5`。两层分开写是因为 cargo-mutants 在「真有存活」时也返回非 0，合并就会把正常红灯误判成工具故障。

**防复发：**

- 用聚合产物判成败时，「空」和「没有」是两件事，而「有内容」也不等于「完整」：先证明完整，再读内容。
- 完整性核对的被减数与减数必须来自不同阶段（计划 vs 结论）。同阶段的两边会在故障时一起变小，差值恒定，判定恒自洽。
- 新写的门禁先在**真实的失败残留**上跑一遍（本轮直接复用中断留下的 `mutants.out/`），再在合成数据上跑一遍防误报；只看「改完还是绿」证明不了它会红。
- 取出来不用的退出码要么用它要么删那行：`tool_status=$?` 写在脚本里挂在那儿，读代码的人会以为已经处理过了。

**证据：** 2026-12-14 实测五场景（把 `scripts/mutants.sh` 从 `count()` 到结尾整段抽出，喂不同 `mutants.out/`）：真实中断残留（计划 7 / 结论 2）→ **rc=6**；同一份残留文件上，原始脚本与「拿 `total_mutants` 当计划数的第一版」都打印「全部被抓住。」并 rc=0（后者就是 13:47 那一轮实测到的），证明那个 `min()` 写法会把中断伪装成正常；合成完整跑（计划 2 / 结论 2）→ rc=0，不误报；`outcomes.json` 缺失 → rc=6；真有 1 个存活 → rc=1（未被误路由成 5/6）；工具崩到零结论 → rc=6。同轮附带成果：`caught.txt` 里出现 `src/app.rs:1156:5: replace xhs_report_text -> String with String::new()`——`xhs_report_text` 原本全仓无测，补上 `xhs_report_text_renders_every_state_the_contract_distinguishes` 后该变异体被当场抓住；`unviable.txt` 那条 `PublishReceipt::neutral -> Default::default()` 证实中立类型无 `Default`，属预期不可行。改动见 `scripts/mutants.sh`（+53/−1）。

**边界：** 本轮只修「跑不完整被判成通过」这一侧，没动 2026-12-13 记录的「MISSING 可能是并行假阴性」，也没把这段核对 `--selftest` 化并登记进 `gates.toml`（那会牵动刚合入的 `just check` 链，留作下一轮）——**下一轮已经做了**：判读逻辑抽成 `verdict_from()`，`./scripts/mutants.sh --selftest` 进 `just fast` / `just check` / CI，登记在 `gates.toml` 的 `mutants-selftest`，过程与「自测全绿不算证据」的教训见下面「自测『9/9 全绿』不说明它在测东西」那条。五场景验证当时用的是临时 harness（`target/` 下，不进仓库），它的可重放性依靠本文的证据段；下一轮换成常驻的 `--selftest`（9 个合成场景，进 CI）之后，这句话只对那 9 个场景之外的部分成立。Windows 未跑。

**可迁移的部分：** 一个只会汇总、不核对汇总的报告器，在故障时给出的不是「未知」，而是「通过」。门禁最怕的不是报红，是在该红的时候给出一句听起来很像结论的话。

## 2026-12-14 同一份卡片有两套编号：card-plan 从 01 编内页，PNG 从 01 编封面

**现象：** `moonpub cards <article.md>` 写出的 `<slug>.card-plan.md` 里是 `## 封面（无页码）` + `## 内页（从 01 编号）`，第一张内页标成 `**01 · 第一节**`；而同一模块里把卡片截成图片的那条路是 `01.png` = 封面、`02.png` 起才是内页。两套编号在同一个功能的两份产物里同时存在，而且下游（合规打包器要按页序取图）消费的是后者。任何人照 card-plan 的页码去找 `01.png` 都会拿错图——拿错的是封面，看上去还是「一张卡片」，不会报错。

**根因：** 编号在两个函数里各写一遍。`build_card_plan` 认为「封面不算一页、内页从 1 开始」，`render_card_pngs` 认为「封面是第 1 页」，两边都是 `index + 偏移` 的字面量，没有任何一处把「谁是 1 号」定成事实。更难受的是我自己：新写的注释里正好写着「编号只能有一份」，而写那条注释时我没去读旧的那个函数——**注释描述的是愿望，不是现状**。

**修复：** 抽出单一取号源：`const COVER_CARD: usize = 1`、`fn inner_card_index(section) -> usize { COVER_CARD + 1 + section }`、`fn card_indices(count)` 用 `iter::once(COVER_CARD).chain((0..count).map(inner_card_index))` 生成整条页序；card-plan 的小节标题、`NN.html` / `NN.png` 的文件名、`manifest.json` 的 `index` 三处一律从它取值。card-plan 的头也随之从「封面（无页码）/ 内页（从 01 编号）」改成 `## 01 · 封面` + `## 内页（02–NN）`。零个小节时旧写法会 `indices[1]` 越界 panic，改成 `match (indices.get(1), indices.last())` 兜底输出一个空的 `## 内页`。下游打包器明确不再重排：`manifest.json` 的 `index` 就是发布顺序（这条写进 `--cards` 的实现与 help note）。

**防复发：** ① 新测试 `card_plan_and_png_files_share_one_numbering`：既断言 `card_indices(3) == [1,2,3,4]`，也断言 plan 文本里出现 `**02 · 第一节**` **且不出现** `**01 · 第一节**`——只断言正向内容不够，旧编号正是以「01 · 第一节」的形状存在，必须把它作为反向条件钉死。② `card_plan_survives_an_empty_section_list` 守住零小节不 panic。③ 加 `--png` 之后 `cards` 的 help note 里写明「编号唯一、01 是封面、下游不许重编号」。④ 通用判据：**一个概念在两个产物里各出现一次，就要问它的名字由谁决定**。如果两处都是 `i + 常数` 的字面量，那它就是两份真相，迟早分叉。

**证据：** 2026-12-14 本机实测。改动前（`git show HEAD:src/cards.rs`）第 245 / 254 / 396 行分别是 `## 封面（无页码）`、`## 内页（从 01 编号）`、断言 `plan.contains("**01 · 第一节**")`。改动后真实二进制跑 `moonpub --articles smoke cards demo-cards.md --png`，产出 `smoke/demo-cards.cards/01.png…04.png`，`file 01.png` 报 `PNG image data, 1080 x 1440`，`manifest.json` 的 `index` 依次 1–4，`demo-cards.card-plan.md` 里第一张内页是 `**02 · 第一节**`。`cargo nextest run --all-features -E 'test(cards) | test(card_)'` 全绿。

**可迁移的部分：** 看到「同一个序号在两个地方各自算出来」就当成缺陷处理，不要等它出错。这类缺陷的特点是**错位但不报错**：两边都能产出结构完整的产物，只有把它们对上的人才看得见。修法也不是「把第二处改对」，而是消灭第二处——把取号变成一个函数，让「改一处另一处跟着变」由编译器保证。

## 2026-12-14 禁词子串匹配把产品名当导流，而 `overall_passed:false` 不告诉你为什么

**现象：** 卡片图源接进小红书打包器后，真机第一次跑就红：`共 4 页卡片，拆成 1 篇；整体通过：false`。屏幕上没有任何原因，要自己打开 `smoke/pkg/note-01/checks.json` 才看到唯一的失败项是 `copy_check.forbidden_hits: ["微信"]`——命中的是第三张卡片的小标题「微信官方编辑器」，来自文章自己的 H2。而 `src/xhs.rs` 在 `compliance.json.overall_passed != true` 时直接拒绝发布（第 343 行），所以这一条误判会把整条链路堵死。本仓库的内容域就是公众号工具，文章标题里出现「微信」是常态而不是意外。

**根因：** 两层。① **禁词表是子串匹配，分不清「词」和「意图」**：`微信` 既出现在「加微信扫码」（导流）里，也出现在「微信官方编辑器」（文章讲的对象）里，字符串层面两者完全相同。② **失败不可行动**：门禁只输出一个布尔，把「哪道闸拦的、怎么改」留给人去反推 JSON。这两条叠起来正好是用户抱怨的那件事——「每个平台都耗时很久」，而耗的不是发布，是猜门禁为什么红。

**修复：** 不删条目（那是真红线），改成**显式、可审计、有边界**的豁免 + 把原因打出来。① `xhs-package --allow-terms <a|b>`：只豁免本次打包，命中的词原样写进 `compliance.json.allowed_terms` 与每篇 `checks.json.allowed_terms`；豁免按精确词条生效，不是「文本里含这个词就整条放行」。② 新增 `NOT_WAIVABLE` 子集（扫码 / 加我 / 私聊 / `http(s)://` / `www.` / 电话 / 手机号 / +86 / GPS / 坐标 / 经纬度 / 真实地名），命中这些时 `--allow-terms` 直接报错——判据写进注释：能不能给出一个不含导流含义的合法主题名。③ 包变红时算出 `blocking_reasons`，并在「命中的都是可豁免词、且用户没给豁免」时直接给出可复制的下一步：`原因：禁词命中 微信；若这些是文章主题里的产品名而不是导流话术，加 --allow-terms 微信 重打包（只对本包生效，会写进 compliance.json 留痕）`。④ 标签和正文共用同一份豁免表，否则会出现「正文能写、标签不能写」的矛盾包。

**防复发：** ① `a_waiver_only_clears_the_term_it_names`：豁免「微信」之后 `加微信扫码` 仍须命中「扫码」——这条钉的是豁免唯一的越界风险（用一个词盖掉整张表）。② `privacy_terms_cannot_be_waived` 钉住不可豁免子集与空输入。③ `not_waivable_terms_are_all_in_the_forbidden_table` 用子集关系钉住两张表的拼写：NOT_WAIVABLE 里写错一个字，后果是那条红线既能豁免又不在扫描表里，静默失效。④ `card_headings_naming_wechat_block_until_waived` 走完整打包路径：先断言红且 `failure_hint` 含 `--allow-terms 微信`，再断言加豁免后 `overall_passed: true`、豁免在两处 JSON 留痕、且 `xhs::plan_package` 放行。⑤ 通用判据：**任何「布尔门禁」在给出 false 时必须同时给出「哪一条」和「怎么改」**，否则用户花在反推上的时间比花在真正修改上的还多。

**证据：** 2026-12-14 本机真实二进制三段实测：不给豁免 → `整体通过：false` + `原因：禁词命中 微信；…加 --allow-terms 微信 重打包…`；给 `--allow-terms 微信` → `整体通过：true` + `已豁免禁词：微信（发布前请确认无站外导流含义）`，`compliance.json` 读出 `{'source_kind':'cards','allowed_terms':['微信'],'overall_passed':True,'failure_hint':''}`，`note-01/checks.json` 的 `allowed_terms` 同样是 `['微信']`；给 `--allow-terms 经纬度` → 打包失败并说明「属于隐私/联系方式类禁词，不能豁免」。相关测试 279 条全绿。

**可迁移的部分：** 黑名单子串匹配 + 硬门禁是一个组合陷阱：匹配层没有语境概念，门禁层没有解释义务，两者都不出错，代价全由用户付。可行的收口是三件事同时做——把「语境判断」显式交还给人（一个 flag，而不是让人改代码或改文章），让豁免留下可事后审计的痕迹（写进产物而不是只写进日志），并给不可豁免的子集划一条能说清理由的线（事实泄露 vs 语境判断）。

## 2026-12-14 四种登录态失败共用一条「不可用」消息，8 秒预算把还剩一年的 cookie 判成过期

**现象：** `xhs-publish` 反复报「登录态不可用」，同一天连错三次。真实情况是 `~/.config/moonpub/xhs-session.json` 里的 cookie 有效期还有一年：手动用 headless Chrome 打开创作者中心，加 `--virtual-time-budget=15000` 仍要 **53.6 秒**页面才稳定，而代码里的等待预算是 8 秒。8 秒内没落到已登录页 → 报「登录态不可用」→ 我去查登录态本身（删 cookie、重新扫码），而坏掉的是那个凭据。另一条同源症状：带 `--temporary-profile` 跑完登录，浏览器关闭时 user-data-dir 被删，登录态没有落到任何地方，下一次运行仍然从零开始扫码。

**根因：** 三个。① **消息合并了不同的事实**：文件不存在、文件读不出来、cookie 注不进浏览器、导航后没落到已登录页，四种成因共用一条文案。其中「注不进」是浏览器侧问题（常见是别的 Chrome 占着 profile），跟登录态过期完全无关，却把人往「重新扫码」上引。② **预算是拍的**：8 秒写于 2026-12-13，那天只验证过「页面会跳到 /new/home」，没测过多久才跳。「SPA 加载慢」和「登录态过期」在实现里是同一个 `Err`。③ **`--temporary-profile` 的隔离范围被理解错了**：它隔离的是 Chrome 的 user-data-dir，不是登录态本身；原来的 `save_session(browser, temporary)` 在 `temporary == true` 时直接 return，等于把「换个干净浏览器」误当成「这次别保存任何东西」，扫码成本白白重付。

**修复：** ① `restore_session` 的返回从 `bool` 改成 `RestoreOutcome`，失败侧带 `RestoreReason { Missing, Corrupt, InjectFailed, NotLoggedIn }`，`hint(reason, session_file, wait_secs)` 为每种成因给一条自己的处置文案——`NotLoggedIn` 明确写「两种可能：确实过期（重新扫码），或加载比 Ns 慢（调大 `MOONPUB_XHS_RESTORE_WAIT_SECS` / `MOONPUB_LOGIN_TIMEOUT_SECS`，**别先删 cookie**）」。② 默认等待预算 8 → 25 秒，并把预算做成 `MOONPUB_XHS_RESTORE_WAIT_SECS` 可覆盖（非法值回落到默认，不给 0 或负数机会）。③ `page.goto` 的 `load` 超时与「导航失败」拆开：`NAV_BUDGET_SECS` 单独一条，注释写明「`goto(...).is_err()` 直接早退等于把『浏览器还在加载』误报成『登录态不可用』」。④ `save_session` 去掉 `temporary` 参数（改成 `save_session(browser) -> SessionSave`）：`--temporary-profile` 也照写 `xhs-session.json`，并打印真实结局（写入 N 条 / 浏览器一条 cookie 都没给则保留原文件不覆盖 / 写失败则明说本次可用但下次要重扫）。

**防复发：** ① 每种 `RestoreReason` 有独立文案与独立测试，`hint` 里必须出现该成因对应的动作，不许再出现「不可用」这种没有动词的判断句。② 断言「默认值不能再是当年那个 8」写进测试（注释带上 53.6 秒这个实测来源），这样下一次有人为了「快」把它调回小值会先撞上一条事实。③ 等待类预算一律留 env 出口，并且把「调大它」写进失败文案——因为用户是在失败时才读到文案的。④ 判据：**一个布尔返回值的函数，如果它的失败有超过一种人需要不同处置的原因，那它就不该返回布尔**。

**证据：** 2026-12-14 本机实测的 53.6 秒（手动 headless Chrome + `--virtual-time-budget=15000`）已写进 `src/xhs.rs` 的 `DEFAULT_RESTORE_WAIT_SECS` 注释与测试注释。代码事实：`src/xhs.rs:572` 现为 `const DEFAULT_RESTORE_WAIT_SECS: u64 = 25;`、`RestoreReason::hint` 四个分支（Missing / Corrupt / InjectFailed / NotLoggedIn）、`save_session(browser: &Browser) -> SessionSave` 已无 `temporary` 参数。同轮 B 站图文动态首次真发（叔本华那条）走的是另一条登录通道，未受本次改动影响。

**可迁移的部分：** 自动化里最贵的一类 bug 不是「功能坏了」，而是「诊断把人的注意力指向没坏的东西」，因为它把多种成因压成一条消息。可操作的做法：给失败一个枚举而不是布尔，然后为每个枚举值配一句**只对它成立**的动词开头处置。同一轮里凡是「先等一会儿再判断」的逻辑，都要回答「这个等待时长是测出来的还是拍出来的」；拍出来的，必须可覆盖，且把覆盖方式写进失败消息。

## 2026-12-14 文本编辑工具在中文密集文件里改单字：隐私禁词表里的地名被静默写坏

**现象：** 用 IDE 的精确字符串替换改 `src/xhs_package.rs`（中文注释和中文词表密集）时，工具返回的成功 diff 里出现了三处我没写过的改动：注释里「拒绝生成」变成「拒绍生成」；同一批替换里 `forbidden_hits` 的测试断言 `云层缝隙透出银河` 变成 `云层缝隚透出银河`；最严重的一处是**禁词表里的真实地名 `鄠邑` 被改成 `郠邑`**。三处都是单个汉字被换成形状或读音相近的另一个字，缩进和语法完全正常，`cargo check`、clippy、测试全绿——因为那三处都不是被程序比较的标识符，而是**程序拿去匹配用户文本的数据**。地名写坏一条，等于「不许泄露真实所在地」这条红线静默失效。

**根因：** 这类工具在写回时走的是「按行/片段重建文件内容」而不是「在原文上做一次字节替换」，长 CJK 序列经过它的编码/分词通路时会偶发替换单个码位。它不会失败，只会返回一个自述成功的 diff。同类风险在别的项目里也出现过（钩子自动改写合法标识符），共同点是**修改通道的输出看起来比它的可靠性更干净**。

**修复：** ① 立刻用 `git show HEAD:<file>` 取出原文，逐字符比对（`[hex(ord(c)) for c in line if ord(c) > 127]`）定位被改坏的码位，用 python 精确 `replace(chr(0x90E0) -> chr(0x9120))` 修回，并顺手把工具留下的行尾空白清掉。② 之后凡是往中文密集文件里写内容，优先用 python 脚本 + `assert count == 1` 锚点，而不是精确替换工具。③ 每写完一批，做一次「码位级复核」：把新增/修改区域的非 ASCII 字符列出来看一遍计数（本轮复核命令：`python3 -c "…for w in ['豁免','拒绍','NOT_WAIVABLE']: print(w, s.count(w))"`）。

**防复发：** ① 给禁词表这类「数据即红线」的常量配一条**与业务无关的完整性断言**：本轮加的 `not_waivable_terms_are_all_in_the_forbidden_table` 只能证明两张表自洽，证明不了它们没被写坏；真正兜住的是「表里的词必须是真实存在的地名/词」这件事由人眼或外部词典校验——已记为待办，不当已成。② 判据：**任何被程序拿去匹配文本的数据（词表、正则、白名单、错误码表），改动后必须逐字符对照来源复核**，因为它的错误不产生编译错误、也不产生测试失败，只产生一个静默放宽的门禁。③ 工具返回的 diff 只用来定位「改了什么」，不能用来确认「改成什么样」；确认要靠自己重读文件内容。

**证据：** 2026-12-14 本机实测。被污染行：`src/xhs_package.rs` 第 76 行 `"郠邑",`（HEAD 第 65 行是 `"鄠邑",`，码位 0x90E0 vs 0x9120），测试断言 `forbidden_hits("云层缝隚透出银河")`（0x969A，应为 0x9699）。修后用 python 从 `git show HEAD` 抽两份 FORBIDDEN 表逐条比对，输出 `FORBIDDEN identical: True 21 21`；同轮再统计可疑码位残留为 `[]`。另一次同类污染（「拒绝生成」→「拒绍生成」）修好后 `拒绍` 计数为 0。

**可迁移的部分：** 把「修改工具的自述成功」当成需要验证的输入，而不是结果。代价分配很清楚：一次码位级复核是几秒钟，一条被静默放宽的隐私门禁是几天都查不出来的事故。选择哪些位置要复核的标准也简单——**那段文本是被程序拿来比较的数据，还是只给人读的注释**；前者必须复核，后者可以放过。

**复现（2026-12-14，同一族第二次中，但方向相反，而且推翻了我自己上一段的那条判据）：** 本轮往 `src/cli.rs` 的注释和 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 里写中文，落盘的文本出现四处近形/近音错字：`扇描器`（应 `扫描器`，0x6247 vs 0x626B）、`扇完` / `扇原始`（同上）、`骶架`（应 `骨架`，0x9AB6 vs 0x9AA8）；文档里另有一处 `拄漏`（应 `抄漏`，0x62C4 vs 0x6284）和一处 `Debug 字串`（漏了 `符`，0x7B26）。与上一段的区别在于通道：那次是工具改坏了**已存在**的字节，这次是**新写入**的内容落地成近形字，两者在 diff 里都显示为「正常的一行」，`cargo fmt`、clippy、`typos`、全量测试全绿 —— 它们都在注释里，而 `typos` 的字典是英文的。修法照旧：按码位用脚本替换并断言每条命中 1 次，末尾 `assert '\u6247' not in s and '\u9ab6' not in s` 确认字符已从文件里消失，然后**回读整条打印出来看**，不能只看工具的 diff。

**由此推翻上一条判据：** 我上一段写的是「只给人读的注释可以放过」，这条太宽 —— 注释是下一个人（和下一个 agent）的执行依据，`扇描器` 不会报错，但会让人以为存在一个叫「扇描」的东西，从而在错误的地方找守卫；红线文档里 `抄漏` 写成 `拄漏` 更直接：那份文档的存在理由就是「这条规则原来写的是什么永远可追溯」。修订后的口径：**技术术语首次定义处、以及被别处引用为依据的那句，一律按数据处理**，即使它语法上只是注释。真正的廉价兜底是同一条 commit 里跑 `git diff | grep -nE '[^\x00-\x7F]'` 之外的抽查 —— 但只有「回读整条」有效，扫一遍计数只能证明字没丢，证明不了字对。

**复现三（2026-12-15，同一族第三次中，通道又换一个：这次是我自己把码点算错）：** 本轮给 `clean.toml` 里 `parse_command` 那笔债重写 `why`，我在工具调用里用 `\uXXXX` 转义输出中文，把「扫描」的 `扫`（U+626B）发成了 `扇`（U+6247），落盘成「重复的 flag 扇描收进 Tokens」。与前两次的通道都不同：第一次是工具改坏**已存在**的字节，第二次是新写入内容落成近形字，第三次是**我手打转义时算错码点**——所以前两次总结的「别照抄屏幕、改完回读」不够，还得加一条：**不要用 `\uXXXX` 手打中文**。需要精确匹配串时改成用字节构造：`target/ev-fixchar3.sh` 用 `printf 'flag \xe6\x89\x87\xe6\x8f\x8f'` 造出坏串、`printf 'flag \xe6\x89\xab\xe6\x8f\x8f'` 造出好串，改前 `grep -cF "$bad" clean.toml` 断言恰好 1，`LC_ALL=C sed -i ''` 替换，改后断言坏 = 0 且好 = 1，最后 `grep -rnl "$bad" --include='*.md' --include='*.toml' --include='*.rs' .` 确认全仓无残留。

**这一条的取证边界：** 写坏的字不会让任何门禁红。`typos` 的字典是英文的；`why` 字段虽然被 `src/bin/check-clean.rs` 读，但它只卡字符数下限（`MIN_WHY_CHARS`），错字一个字符都不少，字数照样过。也就是说这个防线**只有人眼**，而它恰恰是评审要看的那句话——「这条债凭什么存在」写成「扇描」，下一个人会去找一个不存在的扫描器。

## 2026-12-14 文本合并干净、路径必炸：上游把资产扫描抽成函数，我的新图源分支正躲在它旁边

**现象：** 把本轮改动同步到最新 main（上游那条把源内容指纹接进小红书打包，我这侧给同一个打包器加 `--cards` 图源）之后，`src/xhs_package.rs` 报了三处冲突，其中两处只是「双方各自在同一位置追加」，很好解。真正的问题是第三处**根本没报冲突**：上游把 `build_package` 里的 assets 扫描抽成 `collect_sources(&src)`，并让 `source_fingerprint(&src, article)` 复用它；我这侧把图源换成了卡片目录，但 `source_fingerprint(&src, opts.article…)` 这一行的形状一个字都没变。合并后编译通过、clippy 干净、相关测试全绿——因为那些测试全是照片模式。真实卡片打包会在所有活儿干完之后报 `找不到 assets 目录：<src>/assets`，指向一个卡片模式本来就不该存在的目录。

**根因：** 两个改动共同依赖一条不变量——「图源只有一份定义」——但它们在文本上互不重叠：一侧把逻辑抽成函数，另一侧把这段逻辑的输入换掉，落在不同 hunk，git 的冲突检测对这种关系完全失明。形状与同日「同一份卡片有两套编号」那条同族（同一个概念在两处各自决定），区别只是这次两处是**时间上分开写**的，所以连「挨着写」这个提醒都没有。

**修复：** `source_fingerprint` 的签名从 `(src, article)` 改成 `(src, article, cards: Option<&Path>)`，图源解析收进函数内部由 `cards` 决定（`Some` 走 `read_card_dir` 并按 manifest 顺序、`None` 走 `collect_sources`），打包与 `plan_package` 的复核共用这一处；`compliance.json` 新增 `source_cards`，复核时从包里读回来传进去，卡片包不再靠「翻不到 assets 就报无法复核」混过去。

**防复发：** ① 新测试 `card_mode_fingerprint_reads_the_card_dir_not_assets`：没有 `assets/` 的卡片目录必须能算出指纹，且换掉一张卡的字节、或对调两张卡的顺序（编号仍连续）都必须改变指纹——否则「源变过」这道闸对卡片包是空的。② 通用判据：**同步上游之后不能只看「老测试全绿」**；本轮新增了什么模式分支（`--cards` / `--png`），同步后就要把那个模式的端到端命令重新真跑一次，因为老测试覆盖的恰好是没变的那条路。③ 凡是「A 处把输入换成 X，B 处也从同一来源推导 X」的成对改动，把推导收进一个函数，让第二处只能跟着变。

**证据：** 2026-12-14 本机实测（分支同步到 #372 之后）。`moonpub xhs-package . --cards demo-cards.cards --out pkg --article demo-cards.md --allow-terms 微信` → `整体通过：true`，`compliance.json` 记 `source_kind: cards` / `source_cards: <abs>/demo-cards.cards` / `source_fingerprint: 0a9b47e05231a6b0…`；`xhs-publish pkg --note note-01` 预检不再打「无法复核源指纹」的警告。往 `demo-cards.cards/03.png` 追加一个字节再跑同一条预检 → 硬拦：`源内容在打包之后变过…0a9b47e0… → cb2c3e8b…`。`cargo nextest run --all-features -E 'package(moonpub) & (test(xhs) | test(cards) | test(card_) | test(cli::) | test(bili::))'` → 544 passed / 0 failed。

**可迁移的部分：** 「没有冲突标记」只证明两段改动没碰同一批行，不证明它们没依赖同一个前提。合并完要问的那句话是：**这次上游有没有把我依赖的东西换个地方定义？** 具体查法：把本轮新增的模式真跑一遍（而不是只跑测试），以及搜一遍被我依赖的那个函数的调用点有没有变少或变多。

## 2026-12-14 一次 404 就删掉别人写的「实测过」：我没复现那个实验，只是换了个失败方式

**现象：** B 站图文动态真发后，工具打印 `url: https://t.bilibili.com/<dyn_id>`。我拿它请求，回 404，于是判定「这条链接不可用」，改代码删掉那行输出、换成一句「去自己主页核对 dynamic id」，并把结论写进注释。而合并时撞上 main 上另一条注释：`2026-12-13 带浏览器 UA 请求 t.bilibili.com/<id> 回 200`。两条都自称实测，互斥，必须当场判生死。

**根因：** 我那一次确实拿到了 404，但它是一次**没有对照的观察**：没有同时请求一个不存在的 id，也没有把 UA 固定下来。这类前端的路径响应取决于风控是否命中，状态码本身不携带语义。要证明「这条链接证明不了任何事」，需要的是「真实 id vs 编造 id × 带 UA vs 不带 UA」的矩阵，而不是「我这次失败了」。还有一层更难承认的原因：我当时正想找理由否掉一个让我多花时间核实的东西，于是那次 404 被当成了结论，而不是线索。

**修复：** 落一个可重跑的对照矩阵脚本 `writing/assets/2026-12-14-bili-link-01-probe-matrix.sh`（2 个 id × 2 种形状 × 带/不带浏览器 UA，每次同时记状态码、字节数与 `<title>`）。结果：`t.bilibili.com` 带 UA 时真实 id 与编造的 19 位 id 都回 `200 / 3523B / 「动态-哔哩哔哩」`，**逐字节相同** → 壳页面，证不了动态存在（main 那条成立）；不带 UA 回 `200 / 「验证码_哔哩哔哩」` 风控页 → 状态码无信息，main 那句「不带 UA 会被判 404」今天也不再成立。`www.bilibili.com/opus/<id>` 带 UA 时真实 id 回 200 且标题带作者名（「寻月隐君的动态 - 哔哩哔哩」），编造 id 回 404「出错啦」→ 只有这一格区分得开。最终保留原来的 `url:` 行，另加一行 `verify: <opus 链接>`，注释按矩阵重写，并补测试钉住「无 id 时两条链接都不许打出来」。

**防复发：** ① 推翻一条「实测过」的注释，必须交出**对照**：同一批请求里包含一个必定失败的输入。只交出「我这次结果不一样」不算复现。② 判据：**状态码不是内容**。风控型站点的 200/404 会随 UA、频率、时间漂移，结论要绑在标题、字节数这类可比较的东西上。③ 两个「实测」矛盾时，不要挑更近的那次，要重跑那个能让它们分开的实验。④ 这条错误是靠**同步上游**才被暴露的——所以同步不是收尾动作，是免费的复查机会：没有那次冲突，一条错注释加一个被删掉的用户可见输出就进 main 了。

**证据：** 2026-12-14 本机矩阵原样输出（`bash writing/assets/2026-12-14-bili-link-01-probe-matrix.sh`）：

```text
t.bilibili.com             1281542344802304017    UA=chrome :  200 |   3523B |  动态-哔哩哔哩
t.bilibili.com             1281542344802304017    UA=curl   :  200 |   1390B |  验证码_哔哩哔哩
www.bilibili.com/opus      1281542344802304017    UA=chrome :  200 |  20198B |  寻月隐君的动态 - 哔哩哔哩
www.bilibili.com/opus      1281542344802304017    UA=curl   :  200 |   1360B |  验证码_哔哩哔哩
t.bilibili.com             9999999999999999999    UA=chrome :  200 |   3523B |  动态-哔哩哔哩
t.bilibili.com             9999999999999999999    UA=curl   :  200 |   1390B |  验证码_哔哩哔哩
www.bilibili.com/opus      9999999999999999999    UA=chrome :  404 |   5633B |  出错啦! - bilibili.com
www.bilibili.com/opus      9999999999999999999    UA=curl   :  200 |   1360B |  验证码_哔哩哔哩
```

第 1 行与第 5 行逐字节相同，就是「这条链接不校验 id」的证明；第 3 行与第 7 行的差异，才是能用的判据。新测试 `posted_output_adds_the_discriminating_opus_link` 与两条加了 `/opus/` 断言的旧测试同轮跑绿。

**可迁移的部分：** 「我试了，不行」和「我试了两种必不同的输入，它们表现一样」是两种证据，前者只能支持「再查一次」，后者才能支持「改掉它」。写进注释的实测结论如果会给后来的自己下达动作指令（删掉一行输出、换一种判定），就得更严的标准，因为这句话会被当成事实直接执行。

## 2026-12-14 被调用不等于被断言：字号函数流进 HTML，测试只断言了标签名，6 个整函数替换因此静静存活

**现象：** 给 `moonpub cards --png` 写模板模块 `src/card_html.rs` 后跑变异测试（`./scripts/mutants.sh --lib --module card_html`），首轮 88 个变异体 → 抓住 71 / **存活 15** / 超时 1 / 无法变异 1。15 个存活里有 6 个是同一形状：`replace title_font -> (f64, bool) with (0.0, true)`、`(1.0, false)`、`(-1.0, false)`……也就是**把整个函数换成常数，全部测试仍然绿**。而同一文件里形状一模一样的 `body_font`，它的整函数替换变异体当场被抓住。而这几个函数所在的那几行**确实被执行过**——覆盖率对这件事完全无感（项目级行覆盖口径见 `AGENTS.md` / `docs/TEST_COVERAGE_ZH.md`，本轮没有为该模块单独测数）。

**根因：** `title_font` 不是没被用：`cover_html` 调它取主标题字号（`src/card_html.rs:289`），`inner_html` 调它取章节标题字号（`:320`）。但它的返回值只经由 `format!` 流进一段内联 CSS，而既有测试断言的是 CSS 的**属性名与标签**（`contains("overflow-wrap: break-word")`、不含 `<br>`），从没读过那个**数**。于是把标题字号换成 `-1.0`，卡片渲染成一团肉眼看不见的小字，测试一条都不会红。剩下的存活是同一条病根的另一形状：`chars_per_line` 的 `font * 0.62` 换成 `font / 0.62` 会让每行字符数暴涨、四档阶梯边界整体右移，可 `font_shrinks_as_the_content_grows` 断言的是**非递增**——性质在整体平移下不会红；`fit_font` 的 `+`→`*` / `/`→`%`、`strip_bullet` 的 `>`→`>=`、`overflows` 的 `&&`→`||` 同理，都是「值域变了，被断言的属性没变」。与 2026-12-13「拿被测常量去构造输入：补了测试之后，那三个变异体照样活着」是同族的两个方向：那条是**断言太弱**（期望值由被测常量推出，改小常量仍绿），这条是**断言太少**（函数被用进产物，但产物断言不含它输出的那个量）。覆盖率统计「执行过」，变异测试统计「改错了有人发现」，这两件事的差值正好就是这 6 个变异体。

**修复：** ① 补 4 条测试，期望值全部是人按 `TEXT_WIDTH=840` / `TEXT_HEIGHT=980` / `LINE_HEIGHT=1.6` 手算的字面量，不用被测函数推：`body_font_boundaries_are_hand_computed_literals` 钉住正文四档的上下沿（360/361、457/458、581/582、737/738，`capacity(44)=30*13=390` 这类算式写在注释里）；`title_font_has_its_own_ladder_and_is_actually_used` 钉标题四档（78/79、104/105、158/159、213/214），再加一句 `title_font(600).0 > body_font(600).0`——换错表要能被发现；`overflows_is_false_when_the_smallest_font_still_fits`（600 字在 32px 装得下，不许报溢出，杀 `&&`→`||`）；`zero_digit_prefix_is_not_a_list_marker`（`. 空开头` 不是编号项，杀 `>`→`>=`）。② 两个存活不是「缺断言」，是**写法本身养出测不动的变异体**，所以改写法：`replace_pairs` 里手推的 `idx + marker.len()` 游标换成 `split` + `enumerate`——那个变异体把 `+` 换成 `*` 后游标不再前进、函数永不返回，只能靠 120 秒超时判，而超时那一栏从此分不清「真缺口」和「死循环」（同族见同日「六个超时不是测试太慢」条）；第二轮剩下的唯一存活 `54:35 replace < with <= in fit_font` 是**等价变异**——上面的循环已经用同一个谓词试过包括最小档在内的四档，走到那行必然装不下，那句 `capacity(smallest) < need` 恒真，是一句没有输入能让它有区别的重复计算，于是把 `fit_font` 参数收成 `&[f64; 4]`、用 `let [_, _, _, smallest] = *fonts` 从类型取末档、溢出位直接写 `true` 并把理由写进注释，让那一行整体消失，而不是往 `.cargo/mutants.toml` 塞一条 exclude。③ 顺手在 `tests/module_boundaries.rs` 给 `card_html` 登记越界规则（禁 `cdp` / `cover` / `cards` / `push` / `xhs` / `wechat` 等），把这些判据能脱离浏览器被完整单测的**前提**本身钉住。第三轮 88 个 → **抓住 87 / 存活 0 / 超时 0 / 无法变异 1**，脚本 exit 0。

**防复发：**

- 新增一个产出**数值 / 尺寸 / 字号 / 坐标 / 时长**的函数时，先问一句：有没有任何断言读过它返回的那个数？如果它只通过字符串模板流进产物，而产物断言的是标签名或属性名，那这个数就是无主的。
- 断言产物要区分**形状**与**数值**：`html.contains("font-size:")` 证明不了字号正确，`assert_eq!(title_font(79), (80.0, false))` 才能。
- 单调性、非空、"包含"这类性质断言**不能替代边界值断言**：值域整体平移时性质照样成立。
- 期望值一律手算，不从被测常量推导（接 2026-12-13 那条）。
- 存活与超时都要读，但读法不同：超时优先怀疑「变异后永不返回」，解法是消掉算术游标而不是调大超时阈值。
- 变异体的**计划数会随代码形状变**（本轮 88 → 91 → 88），所以「总数一样」不能当对照，只能按位置比对 `missed.txt` / `--list`。
- 结构性边界配一条负向自证：临时给 `card_html` 加 `use crate::cdp;` → `no_module_depends_on_a_layer_it_must_not_see` FAIL 并打出人话，还原后绿。

**证据：** `target/mutants-card-html.log` 首轮 15 条存活逐行可查（`src/card_html.rs:64:5: replace title_font -> (f64, bool) with …` 共 6 条，另含 `32:25`/`32:17`/`38:26`/`47:22`/`47:30`/`54:35`/`111:15`/`345:14`）；`target/mutants-card-html-2.log` 剩 1 条 `54:35`；`target/mutants-card-html-3.log` 打印「抓住 87 / 存活 0 / 超时 0 / 无法变异 1」。完整性按同日 #374 给脚本补的口径回溯核对：`caught 87 + missed 0 + timeout 0 + unviable 1 = 88 == mutants.out/mutants.json 计划数 88`，且 `outcomes.json` 存在，所以那一轮不是被打断造成的空集假绿。调用点：`src/card_html.rs:289`（`cover_html`）、`:320`（`inner_html`），二者由 `src/cards.rs:311` / `:328` 消费。测试见 `src/card_html.rs::tests`。`cargo nextest run --all-features` 全量 2072 passed / 1 skipped。

**边界：** 只跑 `--lib` 档，不含集成测试；`overflows()` 报出溢出之后「人该怎么改」没有验过，卡片正文超过 738 字目前只是报错而不是给建议；`fit_font` 收成定长 `[f64; 4]` 是拿「以后加一档要改类型签名」换掉一个不可判别分支，属于有意取舍，不是免费午餐；真实截图上的字号可读性仍靠肉眼（Chrome 那部分不进单测，是项目既有边界）。Windows 未跑。

**可迁移的部分：** 覆盖率回答「这几行执行过吗」，变异测试回答「这几行改错了有人在乎吗」。一个函数的输出只要没进过任何一条读过那个值的断言，它在测试眼里就不存在——哪怕它决定了最终那张图上每一行字有多大。

## 2026-12-14 自测「9/9 全绿」不说明它在测东西：判据是红的分布，而造变异的工具要先证明替换发生了

**现象：** 上面那条「变异测试脚本把『被打断』读成『全部被抓住』」的边界段自己写着「没把这段核对 `--selftest` 化，留作下一轮」。本轮补上：判读逻辑从脚本尾部抽成 `verdict_from()`，9 个合成场景，第一次跑就 9/9 全绿。而**全绿恰恰是最没信息量的结果**——一条恒绿的自测和没有自测等价，它却已经挂在 `just fast` / `just check` / CI 上了。真正要回答的是下一个问题：把 `verdict_from` 里任意一条核对删掉或改反，`--selftest` 会不会红，红在哪几个场景。

**根因：** 这次没查出被测代码的 bug，查出的是**验证方法自身的两条假通过路径**，都出在临时 harness 上。

- 第一版用正则做替换，模式里写了 `\Q$dir\E` 之类的变量名，而那几个变量在替换语言侧**本身就是变量**：插值之后匹配串变成空串或垃圾，4 个「变异」实际一字未改。它的输出形态是「把门禁改坏了却全绿」——最容易被误读成「这些改动不影响结论」，真相是变异根本没发生。
- 第二版改用行编辑器替换，分支里写 `print n` 把**整行**换成一个片段，生成的变异脚本直接语法崩坏；而外层只看 `ok` / `FAIL` 行，于是那一轮**既没有红也没有绿**。这比假绿更坏：看起来像没跑，实际跑了一段崩掉的脚本，而崩溃被 grep 过滤掉了。

两类失败有个共同点：坏的是**生成变异的工具**，不是被测逻辑，所以被测侧无论多正确都会给出「绿」或「空」这种无法反驳的答复。

**修复：** harness 固定三重有效性检查，缺一即判该变异 INVALID、不计入分布：① 替换锚点在原文里恰好命中 1 次，且替换后文本与原文不同；② `bash -n` 通过；③ `ok`/`FAIL` 场景数恰好等于 9。被测侧把 `verdict_from(dir, listed, status)` 写成纯函数（产物目录作参数），真实跑与 `--selftest` 共用同一份代码，合成场景才喂得进去；`--selftest` 的分派点放在 cargo-mutants 版本检查**之前**，否则没装工具的机器连这道门禁都跑不了。顺手修掉两个既有缺陷：`-h | --help) sed -n '2,24p'` 写死行号，吞掉了 `--shard` / `--max-mutants` / `--install` 三条用法（改成 awk「切到第一条非注释行为止」，行数不再需要手抄）；`[ -f missed.txt ] && sed …` 的 `&&` 尾部退出码陷阱（改成 `if`）。

**防复发：**

- 「自测通过」和「自测有效」是两件事，后者只能靠**把被测逻辑改坏**来证明；而且判据是红的**分布**：全红和全绿同样说明自测没在测东西，只有「每条变异打红不同的场景子集」才说明这 9 条各守一角。
- 生成变异的工具必须自己断言「替换真的发生了」。锚点命中数 == 1、改后 != 改前，两行代码，挡住的是最安静的一类失败。
- 场景之间要能互相证明不冗余：一条子判据被删时，必须有一个场景**只**因它而红（本轮 M5、M6 各只打红 1 个场景），否则那条判据可以静默消失。
- 一次性验证脚本也走 Rust（`rustc --edition 2024 -O` 单文件、放 gitignore 目录、零依赖、不碰 `Cargo.toml`）。本仓 shell / Justfile / CI 里的内联 `python3` 早已清零，临时脚本不是例外——它更容易留下第二套实现口径，而第二套从来没人对账。

**证据：** 2026-12-14 实测，7 个受控变异全部 VALID，未变异基线 9/9 绿（harness 与输出留在 gitignore 目录 `target/mut-verify/`：`verify.rs` + `distribution.txt`）：

| 变异 | 打红的场景 | 仍绿 |
| --- | --- | --- |
| M1 删掉整道完成度核对 | partial_accounting、missing_outcomes_json、zero_conclusions、planned_falls_back_to_list、empty_plan_json_uses_fallback（5/9） | complete_all_caught、missed_blocks、timeout_blocks、tool_failed_without_verdict |
| M2 `-lt` 改成 `-gt` | partial_accounting、planned_falls_back_to_list、empty_plan_json_uses_fallback（3/9） | 含 missing_outcomes_json、zero_conclusions |
| M3 兜底判据 `-gt 0` 改成 `-ge 0` | planned_falls_back_to_list、empty_plan_json_uses_fallback（2/9） | 其余 7 |
| M4 存活 / 超时不再阻塞 | missed_blocks、timeout_blocks（2/9） | 其余 7 |
| M5 删掉工具故障分支 | tool_failed_without_verdict（1/9） | 其余 8 |
| M6 删掉 `outcomes.json` 存在性 | missing_outcomes_json（1/9） | 其余 8 |
| M7 `caught` 误读 `missed.txt` | complete_all_caught、timeout_blocks、tool_failed_without_verdict（3/9） | 其余 6 |

M2 之后 `missing_outcomes_json` 与 `zero_conclusions` 仍然红，说明「存在性」与「计数」是两条不冗余的子判据；M1 打红 5 个而 M5/M6 各只打红 1 个，说明 9 个场景确实分属不同核对。接线侧：`./scripts/check-gates.sh` → OK，10 道门禁与 `check` 链一致；`./scripts/check-invariants.sh` → 60 条（auto 59 / manual 1）；`/bin/bash scripts/mutants.sh --selftest`（3.2.57）→ 9/9 绿。

**边界：** 自测覆盖的只是**判读逻辑**，不覆盖 cargo-mutants 是否真跑、也不覆盖 `--in-diff` 选出的行对不对；进 `just check` 链的是判读（秒级），变异轮本身（实测每个约 100 秒）绝不进链，这条由 `gates.toml` 的 `mutants-selftest` 登记与 Justfile 的成员表对账守住。受控变异的 harness 在 `target/` 下、不进仓库——常驻 CI 的是那 9 个场景，不是这 7 个变异，这张分布表只能按上面的锚点手工重放（锚点漂移会被「命中数 == 1」这条检查当场抓住，不会静默退化）。`.cargo/mutants.toml` 的 `exclude_re` 是否与代码同步，由本轮另一条重钉记录负责，本条没碰。Windows 未跑。

**可迁移的部分：** 任何「证明自己会红」的门禁，验收标准都应该是红的分布而不是红本身。一个只在成功路径上跑过的校验器，和一个恒绿的校验器，给出的是同一种东西：虚假的安全感。

## 2026-12-14 /bin/bash 3.2 把全角标点的首字节算进变量名：门禁在它要解释自己为什么红的那一行先崩

**现象：** 为了回答「没装 cargo-mutants 的机器还能不能跑这道门禁」，把 PATH 收窄到 `/usr/bin:/bin` 再跑 `scripts/mutants.sh --selftest`，脚本在第 4 个场景之后崩掉：`line 258: name\xef: unbound variable`，退出码 127。设计好的 exit 5 / 6 一个都没机会返回——门禁在解释自己为什么红的那一行先崩了。

**根因：** macOS 自带的 `/bin/bash` 是 **3.2.57**（Apple 因 GPL v3 停在 2007 年），而本仓每个脚本的 shebang 都是 `#!/usr/bin/env bash`：一台没装 Homebrew bash 的 macOS 正好命中它。3.2 在双引号里解析 `$name` 时，会把紧随其后的多字节字符的**首字节算进变量名**——`"$name："` 找的是变量 `name\xef\xbc\x9a…`，`set -u` 下当场 unbound。bash 5.x 按字符边界终止变量名，同写法正常。数字位置参数不受影响（名字在第一个非数字处终止），`$_x：` 会。

**修复：** 变量紧贴全角标点一律写成 `${var}`。本轮改动覆盖 `scripts/` 下 4 个脚本共 20 处（`release-pr-check.sh` 10、`evidence.sh` 6、`mutants.sh` 3、`journal.sh` 1；按出现次数算，涉及 17 行；`.githooks/` 实测零命中）。新增守卫 `tests/shell_portability.rs`：按**字节**扫描（判定与 locale 无关，用 `char` 会让同一段代码在不同 locale 下给出不同结论），跳过注释行且按「首个非空白字节」判定；另三条测试分别钉「模式能分辨对错」「扫描器真读到了树（文件数 ≥ 13、行数 ≥ 1500、清单必含 `mutants.sh`）」「`/bin/bash -n` 能解析每个脚本」。登记 `invariants.toml` id=60，`gate = "test"`。

**防复发：**

- **误诊也有成本，先跑最小复现再动手。** 我第一个假设是「stripped PATH 导致非 UTF-8 locale」，照它修就会去给脚本加 `LC_ALL`。用 `LC_ALL=C` + 完整 PATH 实测 9/9 通过，把自己证伪；真因是 bash 版本。两个假设的修法完全不同，而只有一条最小复现能区分它们。
- **命中位置是分布信息，不是巧合。** 20 处里 17 处在 `FAIL` / 报错文案上（另 3 处是正常输出：`evidence.sh:332`、`release-pr-check.sh:378`、`journal.sh:18`）。门禁代码里的中文提示比业务代码更容易带病存活，因为它只在失败分支执行，平时根本没人跑到那一行。
- **手抄的计数必须能复算，并写明单位。** 上一轮记的是「18 处 / 5 个脚本」，本轮对 `git ls-tree origin/main` 重算是 **20 处 / 17 行 / 4 个脚本，`.githooks/` 零命中**；差异来自「行数」与「出现次数」两种口径混用。计数类结论写进文档时要带上单位和可复算的命令。

**证据：** `/bin/bash --version` = 3.2.57(1)-release，`bash` = 5.3.20。三条最小复现：`/bin/bash -c 'set -u; n=x; echo "$n："'` → unbound variable、rc=127；同写法加 `${n}` → rc=0；`bash -c '…'`（5.3.20）两种都 rc=0；`/bin/bash -c 'set -u; set -- a; echo "$1："'` → 正常（数字名不受影响，所以扫描只针对字母 / 下划线开头的名字）。修复前 `/bin/bash scripts/mutants.sh --selftest` 在 `timeout_blocks` 之后崩；修复后同一命令 9/9 通过，且把兜底判据改成 `-ge 0` 后 FAIL 分支能在 3.2 下完整打印 `FAIL planned_falls_back_to_list：期望 6，实得 0` 加明细、rc=1（即「报错行本身」在 3.2 下真的能说话了）。守卫的负向验证（本轮重跑，不是引用上一轮结论）：把 `scripts/journal.sh:18` 的 `${OPS_DIR}` 改回 `$OPS_DIR`，`cargo nextest run --all-features --test shell_portability` 当场红并报出 `scripts/journal.sh:18: echo "已有记录（$OPS_DIR）："`，随后 `cmp` 确认逐字节还原。同一轮里 `system_bash_can_parse_every_script`（就是 `/bin/bash -n`）**仍然 PASS**——违例是运行时界定变量名，不是语法错误，所以 `-n` 根本拦不住它，真正承重的是那条字节扫描。全仓 `scripts/*.sh` 与 `.githooks/*`（14 个文件）的 `bash -n` 与 `/bin/bash -n` 均通过，字节扫描残留 0 处。

**边界：** 字节扫描只覆盖「变量紧贴非 ASCII」这一种 3.2 陷阱，`local -n`、关联数组、`&>`、`${var,,}`、`readarray` 全都能绕过它——bash 3.2 兼容不可能靠一条扫描得到。它也不追踪引号状态，单引号里的 `$n：` 会被过近似误报；这是**有意的取舍**（多报的代价是让人在无副作用处加个大括号，而引号状态机要处理嵌套、`\"`、`$( )` 里的重开，那一层复杂度本身没法用同样强度自证），并已用一个 `must_flag` 用例把取舍钉住：将来谁加了半套引号追踪，这条测试会红。`/bin/bash -n` 在 Linux runner 上跑的是 5.x，只证明语法能过，**证明不了 3.2 兼容**——3.2 的真实执行覆盖只有 macOS 本地。Windows（Git Bash 是 5.x）未跑。

**可迁移的部分：** 一段只在失败分支上执行的代码，是全仓库覆盖率最低、也最容易带病存活的地方——它坏的时候正好是你最需要它说话的时候。给门禁写自测时，先让它说一次错话。

## 2026-12-14 两个 PR 各自重录证据，合并完 main 反而 STALE：证据只能录在合并树上

**现象：** #376 合进 main（`a285338`）后，在 main 上 `./scripts/evidence.sh record` 得 2072 tests / 84.27%，据此开了 #378。`gh pr view` 却报 **CONFLICTING**：main 又前进了一格（`8ee65ed`，#375 从另一条并行分支合入），而那条分支**也**重录过证据（钉 `c3d31cf`，2058 tests / 84.47%）。更要紧的是站在合并树 `8ee65ed` 上跑 `./scripts/evidence.sh check` → **STALE，rc=1**（当前 `10a3752a77cf…`，证据 `d7bc1b8b3cd5…`）：main 上挂着的那份，两个分支都不证明。

**根因：** 证据绑定的是「录它时脚下那棵 src 树」，而这棵树的真值只在合并完成后的 main 上存在一次。并行 PR 各录各的，等于每人替自己的树发一张合格证；后合并的那个必然把 main 留成过期状态——不是谁忘了更新，是流程把「录证据」放错了时点。第二层：`evidence.sh check` 只在本地被主动想起，**没有任何门禁在 main 推进后自动复核它**（CI 里没有对 main 跑的 `evidence.sh check`），所以 main 可以长期 STALE 而五道 CI 全绿。

**修复：** 把 #378 改成录在 `8ee65ed` 上（2097 tests = #376 的 2072 + #375 `linkcheck` 的 25，行覆盖 84.47%，哈希 `10a3752a…`），`check` → FRESH rc=0，合并为 `7922170`。时点规则写进提交信息与 PR：证据录在合并后的 main，不录在功能分支。

**防复发：** ① 一条链上有多个并行 PR 时，重录证据的那一个排到最后，否则它一定冲突；② 提交信息写清「在哪个提交 record、check 前后各是什么结论」，让下一个人能复算而不是只看数字；③ 把「合并完立刻在 main 上 record」固定成收尾动作，且**不与 src 改动混在同一个 PR**——`record` 只接受干净树，混着改根本跑不起来。

**证据：** 三段实测：`8ee65ed` 上 `check` → STALE rc=1（两个哈希都打印出来）；`record` 后 `check` → FRESH rc=0（2097 / 84.47%）；#378 squash 合入后 main = `7922170`，再跑 `check` 仍 FRESH。CI 侧 #378 的 test / coverage / windows-smoke / msrv / secret-scan 五道全 pass。

**边界：** 本轮修的是「时点」，**没有**给 main 加一条自动复核 STALE 的门禁（那需要 push 到 main 后触发的 workflow，或在 `release-pr-check` 里加一问），所以「main STALE 到没人发现」仍可复发；`evidence.sh` 的三道闸本身没坏，缺的是谁在什么时候替 main 跑一次。

**补充（同日 #377 合入后实测）：** 就算把「录在合并树上」做到位，证据的对账范围仍只有 `src/**/*.rs`——`source_hash()` 走的是 `git ls-tree -r <ref> -- src`。#377 新增 `tests/shell_portability.rs`（4 条测试）而没动 `src/`，于是 main 上 `check` 依旧 FRESH、打印「2097 测试通过」，同一棵树实测 **2101 passed / 1 skipped**。闸 2 比的是「记录值 vs 历史峰值」，不是「记录值 vs 当前真实条数」，所以**新增测试永远不会让旧证据变红，只会让里面那个数字悄悄变成旧值**。这不是 bug 而是口径：`tests_passed` 是「录制那一刻的快照」，引用它时必须连录制提交一起说（`evidence.sh show` 会打 `commit`），当前条数一律看 nextest 输出。

**可迁移的部分：** 绑定内容的凭证（证据、快照、构建产物哈希）只能在**最终集成点**生成；在分支上生成的那份，从诞生起就在等着被下一次合并作废。

## 2026-12-14 第二次复测把「9–20 秒」撑到 33 秒：墙钟数字是测量值，不是代码属性

**现象：** 三步链（`cards --png` → `xhs-package --cards` → `xhs-publish`）第一轮复测得 19.70 / 14.64 / 8.78 秒，据此把文档口径从「11 秒」改成「**9–20 秒、中位 14.6 秒**」。同一份代码、同一个二进制，几分钟后第二轮复测得 33.12 / 14.04 / 12.99 秒——上界当场被撑破，刚写进去的区间变成一句假话。

**根因：** `/usr/bin/time` 打的是 wall time，它是「代码 × 当时机器负载」的乘积，不是代码的属性。两次测量之间没有任何代码改动，变的只有背景负载（两轮都在 load 31–41，同机还有别的会话在编译）。第二层：文档格式里没有承载「样本数 / 负载 / 测量日期」的位置，只有区间端点——于是读者把一个 3 样本、带隐含前提的测量结果当成常量，而它下一次出现时只能被「撑破」，不会被「更新」。

**修复：** 两处口径改成带前提的写法：**六轮样本 8.8–33.1 秒、中位 14.3 秒，全部在 load 30–41 下测，没有静置对照组**；对外只说「小时级 → 秒级」这个量级变化。复测脚本入库 `writing/assets/2026-12-14-timing-re-measure.sh`（每轮跑前跑后采 `sysctl vm.loadavg`，并先检查二进制与夹具存在），数字必须能从脚本复放，不能只留在对话里。

**防复发：** 三条判据：① 对外性能数字必须同时写「样本数 + 当时负载 + 测量日期」，三者缺任何一项就只写**量级**（秒级 / 分钟级），不写区间端点；② 新样本进来要**重算**区间与中位并改掉引用它的标题，不许只在旧结论后面追加一段；③ 波动大的那一步单独点名（本轮 `cards --png` 首尾差 4.25 倍，因为它是唯一要启动 Chrome 的一步），否则「平均而言十几秒」会把读者的预期钉在一个不存在的常数上。

**证据：** 同一 debug 二进制（main `7922170` 上重新 `cargo build`）六轮：`cards --png` 11.17 / 9.42 / 4.47 / 19.00 / 9.07 / 5.69 秒，`xhs-package --cards` 8.49 / 5.21 / 4.30 / 13.96 / 4.96 / 7.29 秒，`xhs-publish` dry-run 0.04 / 0.01 / 0.01 / 0.16 / 0.01 / 0.01 秒，合计 19.70 / 14.64 / 8.78 / 33.12 / 14.04 / 12.99 秒。后三轮的每轮前后 `vm.loadavg` 都打在 stdout（36.71 / 31.51 / 31.98 起测）。顺带记一个解析坑：`/usr/bin/time` 在 stdout 被重定向时打 `0.05 real`，在 tty 上打 `… 6.026 total`，脚本第一版只认 `total`，三行结果全是空值——解析外部命令输出时两种形状都要认。

**边界：** 六轮**都**不是静置测量（load 始终 30+），所以「本轮改动有没有抬高静置成本」仍未证；数字是墙钟不是 CPU time，也不含首次的进程冷启动差异；只在 macOS / Apple Silicon 单机测过，Windows 未跑。

**可迁移的部分：** 和同日「证据只能录在合并树上」是同族缺陷：把一个**依赖上下文的快照**当成**可以随身携带的事实**。合格证换一棵树就失效，计时数字换一个负载就变味——凡是这类数字，写进文档时必须把它的测量前提一起写进去，否则下一次它只是在等着被推翻。

## 2026-12-14 「补跑上一轮的变异范围」在 squash 工作流里不成立：差量档测的是提交之间的差，合并后它归零

**现象：** todo 写着「机器空出来后补跑完整 7 个变异体」。回到那条分支上跑，得到两种没用的答复：合并 `origin/main` 之前报 `ERROR Diff content doesn't match source file: src/app.rs line 27`（exit 5），合并之后变成「相对 `10d2e24` 没有 src 代码改动」（exit 4）。上一轮 `--list` 明明给出过 7 个变异体，这一轮既跑不动、也说没东西可跑，而那份 7 条的名单没有存档。

**根因：** 都在 `--in-diff` 的定义里——它是**基点与 HEAD 之间的差量**，不是「我关心哪几行」。两条独立的错位：

- **(a) 差量基准会自己漂。** `BASE` 硬编码 `origin/main`，并行会话一推进，两点写法 `git diff $BASE HEAD` 就把**别人改动的反向**当成我的改动：实测在落后两个 PR 的分支上给出 180 个改动块、src `+168/-3702`，`--list` 据此列出 32 个不属于本分支的变异体并**以 0 退出**。这一条比报错坏得多——一轮看起来完全正常的变异报告，测的却是别人的行。同一棵树按 merge-base 算是 `+0/-0`（那条分支对 src 一字未改）。
- **(b) 差量来自提交，匹配对象却是工作树。** cargo-mutants 拿 diff 里的行内容去核对源文件；未完成的合并让两边不一致（工作树里 `src/app.rs:27` 已是 `use crate::preflight::{PreflightOptions, PreflightReport, preflight_article_with};`，diff 说的却是提交里那版），于是 `Diff content doesn't match source file`。

squash 又叠了一层：改动进 main、提交留在图外（见本文同日「squash 把改动送进了 main」那条），所以「分支相对 main 的差量」在合并后必然归零。**上一轮的范围是随合并消失的，不是随代码消失的。**

**修复：** ① `scripts/mutants.sh` 的 changed 档改成先 `merge_base="$(git merge-base "$BASE" HEAD)"` 再算差量，`$BASE` 不是祖先时打一行提示（祖先成立时 merge-base == `$BASE`，行为一字不变）。② 补跑历史范围的正确姿势是**连基线一起重现**：`git checkout <那次的 squash 提交> && ./scripts/mutants.sh --base <它的父提交>`——本轮据此在 `f2e63a2` / `--base 7a4c5c4` 上复现出与上一轮逐条一致的 7 个变异体并跑完整轮。③ 收口口径换成整模块（`--module receipt`）：契约类代码要回答的是「这个模块现在有没有人守」，不是「这次改动有没有人守」，而后者随合并失效。

**防复发：**

- **差量型门禁的结论是历史快照，过期要连快照一起重建。** 挂「以后补跑 diff 档」的 todo 时，必须把当时的 `--list` 输出（或那两个 SHA）一起写进 todo——脚本、代码、测试都还在，缺的只是那个差量。
- **判断差量档还能不能测到目标，看净差量而不是两点差**：`git diff --numstat "$(git merge-base B H)" H -- 'src/**/*.rs'` 的 `+N/-M`。两点差在基准被推进后给出的「大量删除」是别人的改动反着显示。
- **「没东西可测」的文案必须打出用的哪个基点**（现在提示、exit 4、模式行三处都带短 SHA），否则「通过」和「测错了东西」在输出上长得一样。

**证据：** 三组口径差量 + 一轮完整变异，全部 2026-12-14 本机实测。

| 场景 | 旧口径（两点差） | 新口径（merge-base） |
| --- | --- | --- |
| 干净树、`HEAD=7393f3e` 落后 `origin/main` | 「180 个改动块」、列出 32 个变异体、**rc=0** | 提示非祖先 + 「相对 `f2e63a2` 没有 src 代码改动」、rc=4 |
| 未解决的合并态（4 个文档冲突、src 14 个文件与 HEAD 不同） | `ERROR Diff content doesn't match source file`、rc=5 | rc=4（差量不再指向工作树里不存在的行） |
| `HEAD == origin/main`（祖先成立） | rc=4 | rc=4，无新文案，行为不变 |

净差量对照：`git diff --numstat origin/main HEAD -- 'src/**/*.rs'` = `+168/-3702`，`git diff --numstat "$(git merge-base origin/main HEAD)" HEAD -- ...` = `+0/-0`。

变异轮：`git checkout f2e63a2 && ./scripts/mutants.sh --base 7a4c5c4` → 7 个变异体 / 10 个改动块 / 基线 128s build + 15s test / **9 分钟：抓住 5、存活 0、超时 0、无法变异 2**，脚本 exit 0；账目 `5+0+0+2 = 7` == `mutants.out/mutants.json` 计划数 7；8 份日志全部含 `Compiling moonpub`（共享 target 目录下的假存活防线）。归属：`src/app.rs:1156` 的两条整函数替换 + `src/receipt.rs:82` 的两条 bool 替换都由 `app::tests::xhs_report_text_renders_every_state_the_contract_distinguishes` 抓住（每条日志只执行它，`1968 filtered out`），`src/xhs.rs:223` 的 `delete !` 由 `xhs::tests::xhs_receipt_neutral_mapping_never_inflates_published` 抓住；`unviable.txt` 两条都是 `Default::default()` 形状（返回类型没实现 `Default`，变异体编译不过），**不能记成抓住**。接线侧回归：`mutants.sh --selftest` 9 场景绿、`bash -n` 与 `/bin/bash` 3.2.57 `-n` 均过、`shell_portability` 不被新文案触发；`.github/workflows/mutants.yml` 的每周基点是 `git rev-list -1 --before='7 days ago' HEAD`（真祖先），merge-base 与两点差相等，故 CI 行为不变。

**边界：** merge-base 只修 (a)，不修 (b)——「工作树有未提交的 src 改动且差量非空」仍会让 cargo-mutants 报 rc=5；本轮没有为此加守卫，因为造不出「既有真差量又有脏树」的低成本复现，宁可写明边界（它至少会红）。`--lib` 档只跑 lib 单测，只有集成测试能抓住的变异体会存活。历史提交上跑出的结论只回答「那批改动行当时有没有人守」。全部为 macOS 本地单台机器，Windows 未跑。

**可迁移的部分：** 任何以「相对基线的差量」为范围的检查（`--in-diff`、增量覆盖率、按 diff 触发的 lint、按 `origin/main..HEAD` 取改动行的脚本审计），在 squash + 并行合并的工作流里都有一份**有效期**。要么在有效期内跑完，要么把基线 SHA 当成结论的一部分一起存档。

## 2026-12-14 15 个存活里有一族是「判据抄两遍 + 夹具只喂两种形状」，而删掉一行 `provenance::write` 只有注入才现形

**现象：** `src/render.rs` 第一次跑变异测试（`./scripts/mutants.sh --lib --module render`）：48 个变异体 → 31 抓住 / **15 存活** / 1 超时 / 1 无法变异（49 份日志全部含 `Compiling moonpub`，即每条都真跑了测试）。存活分三簇：① footer 资源路径判据的 6 枚 `||`→`&&`（qrcode 与 follow_image 各三份）；② 二维码缺失提醒的 7 枚（3 枚 `&&`→`||` + 4 枚 `delete !`）；③ mtime 判据的 1 枚 `>`→`>=`。超时那枚是 copy_risk 已记过的第三类（变异后永不返回）。但真正值得记的在下一段：补完测试、变异测试收敛到 **49 个 → 48 抓住 / 0 存活 / 0 超时 / 1 无法变异**（脚本 exit 0）之后，手动注入四处「少做一件事」的改动，**全量测试依旧一片绿**。

**根因：** 三簇存活各有各的来历，四处注入缺口则完全在变异测试的射程之外。

- **抄两遍 + 夹具只喂两种形状，会养出一整族存活。** 路径解析那段判据（`raw.is_empty() || raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with('/')`）原先在 `render_article` 里写着两份，qrcode 一份、follow_image 一份。夹具只喂「空值」和「相对路径」两种输入，`is_empty()` 一短路，后面三个操作数从未被真正求值——`||` 放宽成 `&&` 之后，两种夹具上的结果一个字节都没变。六枚变异体不是六个 bug，是同一个「没人看过这条 `||` 链的另外三个操作数」复制了两遍。
- **只写 stderr 的判据在单测里全盲。** 二维码路径不存在时只往 stderr 打一行 `⚠ …群二维码将不会显示`，渲染本身照旧。没有任何断言看得见 stderr，所以那一族的 7 枚变异体必活：把判据放宽成恒真（每次都警告）或恒假（永远不警告），测试都无感。这条提醒是用户唯一的线索——路径写错的人只会发现线上少一张图。
- **边界没人站过。** mtime 那条 `md_time > html_time`，两条现成用例把时间各拨了 ±60 秒，「恰好相等」这个输入从来没出现过，于是 `>`→`>=` 存活：改完之后「同一秒渲染、同一秒改正文」就从硬拦变成放行。
- **四处注入缺口不属于变异测试能生成的形状。** cargo-mutants 的算子是**替换**（`+`→`-`、`&&`→`||`、`>`→`>=`、整函数替换成默认值），它不会「删掉一整条语句」或「删掉一条方法调用链上的一个环节」。删掉 `crate::provenance::write(...)` 那一行、删掉冒号前的 `.trim_start()`、把 title 的 `escape_json(&title)` 换成裸 `&title`、删掉远程封面下载后的 `remove_file` 清理——四种都是「少做一件事」，没有任何变异体会因此变红。后果最重的是第一处：render 不再写 provenance 记录，`ensure_render_is_fresh` 就查不到指纹，**静默退回 mtime 推断**，而 `git checkout` / `cp` 恰好都会把 mtime 拨新——那道专门为了「改了正文没重渲就推上去」而设的 push 前硬闸形同不存在，全量测试还是绿的。

**修复：** 写法与测试一起改，但重心放在「让判据可被直接观测」。

- 两处路径解析收拢成 `resolve_footer_asset(articles_dir, raw) -> Cow<str>`（本文件里这条判据的唯一真源），二维码缺失判据抽成纯函数 `footer_asset_unreadable(resolved) -> bool`，调用点只负责打印。`Cow` 是为了让「原样保留」和「join 出新路径」共用一个返回类型，不强制复制。
- `declares_pre_wrapping` 的手推 `from = at + PROP.len()` 换成 `for (at, _) in lower.match_indices(PROP)`：推进量不再经过算术表达式，那族死循环变异体与等价变异一起消失；留下的 `at + PROP.len()` 只决定「从哪开始看后缀」，改坏了要么越界 panic 要么看到错误字符，当场红而不是挂住。
- 新增 7 条测试 + 1 条断言（该文件 35 → 42 条）：`resolve_footer_asset` 直接喂五种输入形状（空 / `http://` / `https://` / `/` 开头 / 相对）；`footer_asset_unreadable` 五向（存在的本地文件、缺失的本地路径、空值、两种远程地址）；三个 footer frontmatter 字段各自单独启用 footer；mtime 恰好相等必须放行；provenance 记录端到端（渲染后文件在、三字段齐、改正文并拨回 mtime 仍硬拦）；`build_draft_json` 用手拼 JSON 最怕的字符（`"` / `\`）喂五个字段再用 `serde_json::from_str` 回读；`resolve_cover_thumb` 走两条 mock 应答后断言目录里没有 `_cover_download*` 残留。另外给「冒号前有空格也算同一个声明」这条宽容补了一条断言——不是发明需求，是让将来的改动必须显式选边，而不是在无声中把它改掉。

**防复发：** 六条。①**同一段判据在同一个文件里出现两遍，先收拢再跑变异测试**——否则一轮下来你会看到六枚存活变异体，而它们只需要一次修复。②**夹具要按判据的操作数个数配齐输入形状**，`is_empty()` / `starts_with()` 这类会短路的链尤其要逐个操作数单独站一次；只看「测试覆盖了这个函数」不算覆盖。③**只往 stderr 写东西的判据一律抽成纯函数**，别指望单测捕获 stderr。④**边界值要有人站「恰好相等」**：`>` / `>=` 的差别只在相等那一刻显现，夹具只拨 ±1 秒就永远看不出。⑤**变异测试 exit 0 之后必须再做一轮删除型注入**：四类盲区（删一条语句 / 删一整条方法调用链 / 改常量字面量 / 改数组或查找表判定）逐条来，每条注入后立即恢复、并配至少一枚正向对照证明注入工具有效——没有正向对照，全绿可能只是工具没跑起来。⑥**引用变异测试数字前先确认它绑的是手上这棵树**：本轮记下的 sha256 与事后核实的文件差了两枚注释错字（`敷`→`喂`），靠 IDE 的 Local History 取出被测那一版逐字节比对、再用 `--list` 的 49 个位置与跑前完全一致，才敢判定该差量惰性（注释不进变异体）。别把「跑的时候没报错」当成「这个数字还属于当前工作区」。同一次外部保存还把 `invariants.toml` 里 76 行数组元素的缩进从 2 空格改回 4 空格，`taplo fmt --option reorder_keys=true --check`（pre-commit 钩子与 `just check` 的同一口径）当场红——修之前先用 `diff -w` 证明差量是纯空白、修之后复核 `--check` 与 `check-invariants`，因为仓库里没有 `taplo.toml` 兜住口径，任何工具按自己的默认值保存都会再翻回去。

**证据：** 2026-12-14 实测。首轮：`48 mutants tested: 31 caught, 15 missed, 1 timeouts, 1 unviable`（超时那条的日志显示 `SIGTERM [116.334s]`、目标测试一条没跑完、连带 392 个测试没跑完；无法变异那条的日志是 `error:`||`operators are not supported in let chain conditions`）。重构后第二轮：49 个 → 48 抓住 / 0 存活 / 0 超时 / 1 无法变异。首轮注入：J1（删 `provenance::write`）/ J2（删冒号前 `trim_start`）/ J5（去掉 title 的 `escape_json`）/ J6（删远程封面 `remove_file`）四条 `exit=Some(0) fail_count=0`，即**一片绿**；正向对照 J3（`const PROP` 改成不匹配的串）由 `preview::tests::preview_refuses_an_artifact_written_by_an_old_renderer` 抓住、J4（`COVER_EXTENSIONS.contains` 放宽成恒真）由两条 `property_tests` 抓住，`restored: true`。补测试后回注：六条全部 `exit=Some(100)` 且各自归属到对应的新测试（J1 → `render_writes_the_provenance_record_the_staleness_gate_reads`，J2 → `prose_that_mentions_pre_wrapping_is_not_a_stale_artifact`，J5 → `build_draft_json_escapes_every_field_the_author_controls`，J6 → `resolve_cover_thumb_removes_the_temporary_download`），`restored: true`。最终重跑：`49 mutants tested in 12m: 48 caught, 1 unviable`，脚本 exit 0（`missed.txt` / `timeout.txt` 均 0 行、`caught.txt` 48 行、`unviable.txt` 1 行、`mutants.out/log/` 50 份日志全部含 `Compiling moonpub`）。门禁：fmt / typos / clippy `-D warnings` 干净，全量 `cargo nextest run --all-features` **1832 passed / 1 skipped**，`check-invariants` **51 条**（auto 50 / manual 1，新增 id 51），`check-gates` 9 道一致。**诚实边界**：那 1 枚无法变异是 let 链里的 `&&`→`||` 被编译器直接拒收（`||` 在 let 链条件里不受支持），属语言限制不是缺口；注入只覆盖列出的六处，不是穷举；本轮零新增 `exclude_re`；跑的是 `--lib` 快速档（不跑集成测试）；没有真实微信发布验证；未提交、未 push。

**可迁移的部分：** 变异测试回答的是「这行要是改错了，有没有人发现」，而它的算子只会**改**、不会**删**。一个模块里最贵的那类缺口往往长得像「少做了一件事」——少写一条记录、少转义一个字段、少删一个临时文件——它不会让任何变异体变红，只有你真的把它删掉一次才知道。绿灯不是结论，是一次提问的机会。

## 2026-12-14 重构 885 行的解析器之前，先把它的行为 dump 成 303 行基准表，期望值一条都不许手写

**现象：** `src/cli.rs::parse_command` 长 885 行（按 `check-clean` 的口径），49 条命令分支里手抄了 14 份 `while let Some(flag) = extra.next()` 扫描循环、25 处 `UnknownOption(v.to_owned())`、24 处 `UnknownCommand(v.to_owned())`。既有测试全绿（`src/cli.rs` 里 177 个 `#[test]`），于是看起来「重构只是把重复代码收起来，风险很低」。真正的风险是另一种形状：把某条命令的重复带值 flag 从「后值覆盖」悄悄改成「第二次就报错」，或者把 `UnknownOption` 与 `UnknownCommand` 的分工弄反 —— **这两种改动都不会让任何一条既有测试变红**，而它们是用户每天会撞上的错误提示。

**根因：** 既有测试是**功能测试**，不是**行为快照**。它们断言「`moonpub publish a.md --target wx` 能构造出对的 `Command`」，几乎不断言「同一批 token 换个顺序、多给一个、给两次，报错是什么形状」。而重构的定义恰恰是「只改结构、不改行为」，这里的「行为」有一半住在错误路径里：`--note n --all` 报冲突而 `--all --note n` 放行这种顺序依赖、`test-yulan --title <title>` 那类描述性 usage label、未知 flag 与多余位置参数谁先报错。这些东西一条都没被逐字钉住时，「测试全绿」证明的只是「我改完之后，测试**想到**的那部分仍然成立」，跟「行为没变」是两个命题。

**修复：** ① **动手之前先建基准表**：`git show HEAD:src/cli.rs > target/cli.rs.bak` 留住原实现，在**未改动**的实现里加一个 `MOONPUB_CLI_GOLDEN=bless` 分支，把 303 条 argv 的 `format!("{:?}", parse_command(...))` 全部打出来粘进 `const GOLDEN: &[(&str, &str)]`（`src/cli.rs` 的 `mod tests` 里那张表；定位给符号锚点不给行号，理由见「防复发」新增那条）。303 条期望值**没有一条是手写的，也没有一条是从新实现 dump 的** —— 后者等于让被审查的那次改动自己出具无罪证明。② 锁 `Debug` 串而不是 `Command` 值：要保住的是用户可观察的全部行为，一张表同时钉住 `Ok` 与 `Err` 两侧，不必为每个错误形状单独写一条断言。③ **表自己要有门禁**：`GOLDEN.len() >= 300` + argv 不许重复（都在测试 `parse_command_golden_shapes` 里，取法 `grep -n 'GOLDEN.len()' src/cli.rs`）。前者防止有人靠删掉难过的行让基准「通过」，后者防止同一条 argv 出现两次却各写一个期望（那等于没钉住）。④ 语料特意补三类易写反的形状：重复带值 flag 是覆盖还是报错、开关重复出现、未知 token 与多余位置参数的优先级。`cover-safe-zone a.md --out o1 --out o2` 钉的是 `out: Some("o2")`（后值覆盖，表里 argv 为 `cover-safe-zone a.md --out o1 --out o2` 的那一行）—— 收敛重复时若把它套进「只许一个位置参数、其余一律拒」的 `one_path`，这一行立刻红。⑤ 之后每一批转换都跑这张表，零编辑通过才继续；收尾 `cargo fmt --all` + `cargo nextest run --all-features` → 2116 passed / 1 skipped。⑥ 合并 origin/main 四轮后每合一次都给这张表追加新命令的用例（上游原样进树先 bless、再改写成 `Tokens`），同一取法实测 353 条，2212 passed / 1 skipped。

**防复发：**

- 重构一个「行为主要在错误输出里」的函数之前，先把它当前的输出 dump 成表。表建不出来，说明你还不知道自己在保护什么。
- 期望值只能来自**未改动的实现**。改动之后再 dump，表无论多完整都没有证明力。
- 基准表要带条数下限与去重断言，否则它是一个可被削弱的对象，而不是门禁。
- 拼接基准表必须**按行定位**，不能按子串匹配：rustfmt 会把一条 row 折成多行，`"\n    ];"` 这种子串在同一文件里出现不止一次（本轮实测撞到过「head count in out: 2」）。正确做法是匹配 `startswith("    const GOLDEN: &[(&str, &str)] = &[")` 的行 + 其后第一个「4 个空格加 `];`」的整行，并在写盘前断言表头出现 1 次、行数等于预期、argv 无重复。
- 每收敛一处重复，若某条命令不收，就把**为什么不收**写成注释（`parse_xhs_publish` 的 `--note`/`--all` 与 `--execute`/`--probe` 是两条方向不同的顺序依赖，塞不进「每个闭包只碰自己那个槽」的声明式模型）。不写理由，下一轮会把它当成漏改的重复再收一次，而那次收拢就会改掉行为。
- 证据里写**绝对行号**必然随合并漂移：本条初稿留下的 `src/cli.rs:2017-2858` / `:2877` / `:2883` / `:2743-2744` / doc 示例 `844` / `848` / `849` / `parse_xhs_publish` `1679`，在合并 origin/main 四轮之后全部错位（上游在同一文件插入新命令、rustfmt 又重排了 GOLDEN 的行），行号还在但指向的是别的代码。改成函数名 / 测试名 / 表里的 argv 作锚点，并附一条可复算的 `grep` 取法 —— 只能复算的定位才叫证据，会漂的定位是陷阱。

**证据：** 提交 `0fe452d`（门禁）+ `7f801e4`（重构，2 files / +1577 / −637）。GOLDEN 块在 `src/cli.rs` 的 `mod tests` 里（原写「行 2017-2858」，合并四轮后已漂移，改按符号定位），条数当时实测 303（124 条单行 + 179 条多行；取法：`awk '/const GOLDEN: &\[/{f=1} f&&/^    \];/{exit} f' src/cli.rs | grep -cE '^        \("'` 加上同款 `'^        \($'`），合并上游四轮后同一取法实测 353（127 + 226）。重复形状收敛前后计数（同一棵树 `grep -c`，基准是 `target/cli.rs.bak`）：`while let Some(flag) = extra.next()` 14 → 2（剩的两处是 `Tokens` 的 doc 示例、`parse_xhs_publish` 有意保留的那一处）、`UnknownOption(v.to_owned())` 25 → 1（仅剩 doc 示例同一处）、`UnknownCommand(v.to_owned())` 24 → 1（同上）。合并后复核：`grep -cF` 三个形状在 `src/cli.rs` 的命中数是 2 / 1 / 1，与当初写下的目标值一致。`parse_command` 885 → 467 行由 `check-clean` 与 `clean.toml` 的账面值双向钉住；上游又落地四条新命令后账面涨到 478，涨的行全部来自上游而非本轮（逐笔 why 写在 `clean.toml`）：涨红、降了不同步也红。落地后按**最终进 main 的那棵树**补跑一轮变异测试：`src/cli.rs` ∩ 相对 `629f9f8`（squash 提交 `9260037` 的父提交）的改动行 = **64 个变异体 → 抓住 39 / 存活 0 / 超时 2 / 无法变异 23**（四栏之和等于 `mutants.out/mutants.json` 的计划数 64，`missed.txt` 为 0 字节；两条超时与上一轮同两条，是 `Tokens::run` 里 `pos += 1` 被换成 `*=` / `-=` 后游标不收敛，属被抓）。取交集的办法是 `cargo mutants --test-tool nextest --jobs 4 --file src/cli.rs --in-diff <629f9f8..HEAD 的 -U0 差量> -- --lib`，而不是 `./scripts/mutants.sh --module cli` —— 脚本的 `--module` 分支不再叠 `--in-diff`（取法 `grep -n 'MODULE' scripts/mutants.sh`），拿到的是整模块；`cargo mutants --version` = 27.1.0 与脚本钉死的值一致，`--list` 复核计划数与结论数都是 64。**squash 的连带后果在这一条里兑现了**：本段点名的 `0fe452d` / `7f801e4` 与合并提交 `87c8f0b` 在 PR #392 squash 入 main 之后都不在 `origin/main` 的祖先链上（`git merge-base --is-ancestor <sha> origin/main` 非 0），只有 `629f9f8` / `9260037` 两个 main 提交和 PR 号仍可复算 —— 与同日那条「squash 把改动送进了 main，却把提交留在了图外」是同一件事的第二次发生。

**边界：** 基准表只覆盖 `parse_command` 这一个函数，不含它之后的执行路径。钉的是 `Debug` 输出，而 `Debug` 是实现细节 —— 将来给 `Command` 加字段会让整表过期；这是有意的（加字段本来就该重看一遍用户可见形状），代价是重 bless 时必须在提交信息里写清「该变什么、为什么」，否则这张表会退化成改动自带的通过证明。本轮只拆收益最大的一处：`parse_command` 剩下的 478 行（合并上游后）仍是命令分支的 match 本体，按域切分没做，作为在册债登记在 `clean.toml`。

**可迁移的部分：** 「测试全绿」在重构场景里是一句很便宜的话：它衡量的是测试想到的行为，不是被改代码实际的行为。把当前行为整体 dump 成静态表（characterization test）之所以划算，是因为它不要求你理解代码 —— 不理解也能保住行为，而理解错了才会改坏行为。表的价值上限等于语料对易错形状的覆盖，所以建完表该问的下一个问题不是「还测了哪些命令」，而是「哪三种改法能骗过这张表」。

## 2026-12-14 我写下一条不存在的「索引漏了三节」，而给这件事加守卫时又当场抓到两个真问题

**现象：** 本轮给 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的「外部参考与 CLI 入口」节加一条红线，要同步 `AGENTS.md` 的索引。我拿会话上下文里注入的那份 `AGENTS.md`（写「共 141 条、98471 字节」、12 节）当基准，对着 worktree 里的文件数出 170 条 / 15 节，于是下结论「索引漂了 36 条、整节漏了三节」，还把这句连同「本文 2026-12-13 已记过同款（当时索引 131 / 实测 134）」一起写进了经验库。逐条回查后全部不成立：`7f801e4` 上索引自述 **169 条 / 118365 字节 / 15 节**，与文件逐字节一致；`141 / 98471 / 12 节` 属于**另一条分支**（`b912f0f`、`8ce5b86`，即主工作区当前 WIP 的血统），在那里同样自洽；`131 条 / 84585 字节` 是提交 `2b8086f` 的索引自述值，不是任何一条经验记录，grep 本文件零命中。两份数字都没错，错的是我把两棵树当成同一份文件的「声称值」和「真实值」。

**一次事后更正（同日第三轮合并之后）**：上面那句「不成立」只对**已提交的树**成立。同一天主工作区另一条分支（`codex/bili-image-post-metadata`）的**未提交工作树**确实漂过 —— 红线正文改了、`AGENTS.md` 表头还没跟上的中间态。那次的具体字节数只留在聊天记录里、没留下可复算的取法，所以按本文防复发 ① 不写进来；能复算的只有已提交树的状态：本分支四轮合并后 `grep -c '^- ' docs/ARCHITECTURE_BOUNDARIES_ZH.md` = 173、`wc -c` = 125626、16 节，与 `AGENTS.md` 的两处声明一致。反面证据恰好是那条未提交树：写本条时它的字节数是 110977，2026-12-15 回查已是 113368（条数仍 146，两处副本同步）—— 把别人的未提交工作树的数字钉进永久记录，它一定会漂；只有挂在提交上的数才不会。守卫的价值也在这里：它拦的就是「正文改了、表头没改」那个中间态，而中间态只活在提交之前 —— 所以「逐提交对账找不到失效」与「确实漂过」两句可以同时为真，只要说清比的是哪个状态。

**根因：** 三层。① 注入上下文的文件快照**不带 revision、不带分支**，排版和真文件一模一样，看起来永远像现状；跨 worktree 干活时它描述的是另一棵树，而我没为它建立来源就直接引用。② 落盘前没执行「写进永久记录的每个数字都要现取」：那三个数字来自记忆和上下文，不是来自命令。仓库本来就有「先验证真实状态，再下结论」，我把它用在核对别人写的文档上，没用在即将由我自己写下去的那一句上。③ 那句「已记过同款」是**回忆**而不是检索结果，而 grep 返回 0 时我的第一反应是「记录被删了」，不是「这条不存在」—— 一个只会解释成支持证据的否定结果，等于没有否定结果。代价在经验库里被放大：`ENGINEERING_LESSONS` 是下一轮 agent 的输入，一条假的「已经修过」会让下一轮跳过真实检查，我差点给这套机制投毒。

**修复（分三段，后两段才是本轮真正抓到的东西）：** ① 改写记录本身，不在后面追加「更正段」—— 错误版本留在原处会继续被检索命中。② **守卫照加，但理由换成实测到的漂移**：扫最近 40 笔改过该文件的提交，只有 `09abaec` / `dd77dd6` 两笔不一致，索引写 78029 字节而 `git cat-file -s` 实测 79114 / 79177（差 1085 / 1148），**条数与节数当时都对** —— 真实失效模式是「改了正文没改表头字节数」，不是整节漏列。新增 `agents_boundary_index_matches_the_boundaries_file`（`tests/doc_version_contract.rs`）：真值从红线文件里数（按行首 `##` 分节 + 数节下顶层 `-` 列表项；字节走同一份文件的 metadata，等价 `wc -c`），索引值从 `AGENTS.md` 里解析，两边都不硬编码；登记 `invariants.toml`（当时 id=61，合并 origin/main 后本分支两条抬号为 id=64/65，取法 `grep -n 'agents_boundary_index' invariants.toml`）。③ **同一份账还有第二处副本，是加完守卫才发现的**：`AGENTS.md` 的 `## 文档同步点` 里另有一句「……的唯一 真源是 `docs/ARCHITECTURE_BOUNDARIES_ZH.md`，共 N 条、按模块分节」，我改索引 169→170 时漏了它，而守卫只比对索引表头那一行，全绿。于是把检查扩成「`AGENTS.md` 全文任何『共 <数字> 条』都必须等于真值（表头那行除外，避免同一处报两遍）」，并把这一处副本对齐。

**防复发：** ① 写进 lessons / PROGRESS / CHANGELOG 的数字，落盘前用一条命令现取，并在证据段附上取法（命令 + revision）；给不出取法的数字不写。② 上下文里的文件快照只用于**定位**，不用于**比对** —— 它没有 revision，就永远不能出现在「实测」那一段。③ 「上一轮已经记过 / 修过」这类回忆性前提，先 grep 再写；grep 零命中是「这条不存在」的证据，不是「记录丢了」的证据。④ 抄一个数字之前先全仓 grep 它有几分副本；守卫要覆盖**所有**副本，只盯其中一处等于给「各抄各的」留活路。⑤ 新守卫必须逐条负向扰动，而且要扰动到**每一种坏法各自报出自己那一行**；「跑一遍看到红」不够，红在别的分支上不算证明。⑥ 同类守卫取值方向要对称（真值取自被索引文件、断言取自索引文档），任何一侧写死，它就退化成「改数字的人顺手把测试也改了」。⑦ 用切片删临时 debug 代码要立刻复跑扰动：本轮删 `let stray_dbg` 到 `assert!` 之间那一段时，把 `for value in stray { drift.push(...) }` 和整段字节数检查一起删掉了，扰动 D 与扰动 A 的第二行同时消失 —— 删完不看输出等于没删。⑧ 「这条 bug 不存在」的取证范围要写清是**已提交的树**还是**当前工作树** —— 未提交的工作树是第三个状态，回查前先 `git status` 确认自己比的是哪一版。

**证据：** 逐提交对账（对最近 40 笔改过 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的提交，比 `AGENTS.md` 索引三口径 vs `git cat-file -s` / `git show` 后 `grep -c`；临时脚本未入库）→ 仅 `09abaec`、`dd77dd6` 报 `BYTES!`。三口径对照：`7f801e4` 索引 169 / 118365 / 15 == 文件；`b912f0f` 索引 141 / 98471 / 12 == 文件；本轮加一条后 170 / 119509 / 15；合并 origin/main 四轮后同一取法仍是 173 / 125626 / 16 节（两个计数法双向对账：全文 `^-` == `##` 之后的 `^-` == 173）。负向扰动五种（`AGENTS.md` 每次改完立刻按 backup 全文还原并断言字节相等）：改表头两个数字 → `索引写共 169 条，实测 170 条` + `索引写 118365 字节，wc -c 实测 119509 字节`；单节条数抄旧 → `「外部参考与 CLI 入口」索引写 12 条，实测 13 条`；删掉整行 → `节数不符：索引列了 14 节，红线文件有 15 节` + `索引漏了「外链可达性探测（linkcheck）」这一节（真值 8 条）`；节名改成 `Obsidian 插件组` → `索引漏了「Obsidian 插件」这一节（真值 17 条）` + `索引里的「Obsidian 插件组」（17 条）在红线文件里不存在`；只改文档同步点那份副本 170→169 → `AGENTS.md 里还有一处写共 169 条，红线文件实测 170 条`。守卫第一版对最后这一种是**绿的**，两个原因叠加：一是 `str::match_indices` 交出的是匹配到的那一段本身（std 文档里 `"o"` 那个例子），不是从匹配处到结尾的余文，我按「余文」写，`strip_prefix` 后拿到空串、`digits.is_empty()` 恒真、整段检查恒真；二是删 debug 时误删了 push 循环。改成按返回位置切原串 + 补回两段后五种扰动全红、还原后 `cargo nextest run --all-features agents_boundary_index_matches_the_boundaries_file` → 1 passed。另外 `cargo clippy --all-targets --all-features --tests -- -D warnings` 在分节循环上报 `collapsible_if`，改成 `else if ... && let Some(...)`（edition 2024 支持 let 链）。同一条纪律回查时又抓到一处我自己刚写下的数：`invariants.toml` id=60 的 why 写着「32 个超 100 行函数一路静默绿」，而 `clean.toml` 从门禁落地那笔提交（`0fe452d`）起记的就是 24 笔 `lines` 超标，把该提交的 `src` 用 `git archive` 解出来、`check-clean --root` 复核同样是 24 —— 32 无从复现，已改成 24 并在 why 里写明取法。`./scripts/check-invariants.sh` 由 60 条变 61 条（auto 60 / manual 1，上限 2），合并四轮后实测 65 条。

**边界：** 守卫证明的是「索引与全文所有『共 N 条』副本都等于文件当前的条数与字节数」，**不证明红线内容写得对**；按行首 `##` 与顶层 `-` 计数是启发式，有人把一条红线写成有序列表或缩进续行，计数会静默变化，而守卫只会要求把副本跟着改 —— 它可以靠改数字来满足，不靠人复查内容。把字节数纳入比对会让「只改一个标点」也变红，这是有意的取舍：换来的是「索引与文件同源」不必每人重新约定怎么数。**而本轮真正的错误（把上下文快照当现状）没有任何机器门禁**：它落在写作纪律层，`invariants.toml` 那条索引守卫（当时 id=61，现 id=65）守的是「守卫存在且挂在 check 链上」，守不住「证据段里的数字是不是现取的」—— 那条只能靠「证据必须附取法」的人工约定，成本是一次 grep。

**可迁移的部分：** 上下文注入的文件内容是**缓存**，不是**当前状态**；它不带 revision，无法自证新鲜度 —— 凡要拿它和磁盘做「声称 vs 实际」的比较，两边都得重新取。「我记得上次修过」是同一种没有 revision 的缓存，唯一验证方式是 grep。文档里凡是自指的规模数字（「共 N 条」「N+ commands」「22 种封面」「31 个主题」）都是负债，写下它的那一刻同时回答「**谁在我改错它的时候变红**」，并 grep 一遍它有几分副本；答不出来就删掉数字、改成指向真源的链接。最后一条最反直觉：给一件「以为存在的 bug」加守卫也是有价值的 —— 守卫没抓到那个 bug（它不存在），但它在写的当天抓到了两个我从没打算去找的东西。

## 2026-12-14 模块头写着「这条由 `tests/module_boundaries.rs` 守着」，而那条规则根本不存在

**现象：** 写 `src/youtube/browser.rs` 时在模块头填了一句「`tests/module_boundaries.rs` 把「youtube 不依赖 cdp/wechat/xhs/bili」写成结构约束」。轮到登记架构边界时去读那个文件，`RULES` 里的模块只有 provenance / error / markdown / card_html / cover / wechat / http_client / protocol / status / bili **十条**，youtube 一条都没有——那句话在描述一个不存在的工件。同一轮里还有两处同族漂移：`ErrorCode::ALL` 登记了 `youtube_api` / `youtube_auth` 但没有任何失败路径能构造它们；`parse_kids` 除了对外文案承诺的 `yes|no` 还接受 `true|false`。三处的共同点是：**声明与实现各自生长，而只有一个方向有工具在看着。**

**根因：** 三层。① 人写注释时是**向前声明**（「这段代码应当被这样守」），而不是向后报告（「这个测试此刻确实存在」），两者在写下的那一刻可能一致，其中一边改动时不会提醒另一边。② 现有守卫只做单方向对账：`every_classified_code_is_in_the_registry_and_vice_versa` 恰好是**双向**的，所以它逗出了死码；而「注释里提到的测试名 / 规则名」没有任何检查会因为指向的工件不存在而变红——`check-invariants.sh` 只验「登记表里的 guard 符号在不在」，不验「文档声称有守卫的地方真有没有」。③ 局部过滤会掩盖反向守卫：只跑 `cargo nextest run youtube::` 时，`--kids` 与错误码那两处漂移动不会红（守卫分别住在 `src/protocol/error.rs` 与 `tests/`）。改共享注册表必须跑全量，不是谨慎是必需（死码那条在本文「高优先级经验」里已有同名条目，本轮是同一条坑复发）。

**修复：** 三处都补齐事实而不是改口径摘守卫。① `tests/module_boundaries.rs` 新增 `Rule { module: "youtube", forbidden: [app, cdp, cover, markdown, publish*, push*, render, ship, status, wechat, xhs*, bili] }`，`why` 里点名「为什么 `cli` 不禁」（`youtube::cli` 依赖 `cli::flag_value`，`bili::cli` / `radar::cli` 是同一先例），并在扫描器自检的已知边清单里补 `youtube->http_client` / `youtube->receipt`——自检那条不能省，删了整组规则会变成恒真。② `src/protocol/error.rs::all_failures()` 补构造两个变体（403 quotaExceeded 与回调超时），而不是把码从 `ALL` 摘掉。③ `parse_kids` 只收 `yes|no`，测试改名为 `kids_only_accepts_the_documented_words`，反例清单补成 `1/0/on/true/false/true-ish/空串/maybe`——**`true|false` 必须反例里在列**，否则下一个人又会「顺手加一个」。

**防复发：**

- **模块头凡是写「X 由 `tests/Y.rs` 的某条规则守着」，同一次提交里必须真的动 `tests/Y.rs`。** 这句话不能比代码先到。
- **新增一条结构约束必须配负向自证**：临时造一个违规文件跑一次，确认它红、报出越界项，删掉再确认回绿。没有这一步，没人知道那条规则是不是恒真装饰。
- **对外契约窄于解析器时，改解析器**（而不是把文档放宽）：调用方是按文档写的，解析器多收一个词就是文档在说谎。
- **改共享注册表跑全量**，局部过滤只证明被改模块绿，证明不了反向守卫与跨文件对账绿。

**证据：** 探针实测：在 `src/youtube/` 放一个 `zz_boundary_probe.rs`（`use crate::cdp;` + `use crate::wechat;`）后 `cargo nextest run --all-features --test module_boundaries` 报 `FAIL … 架构边界被打破（2 处）` 并逐条指名 `cdp` 与 `wechat`；删探针后 6/6 全绿（含 `every_rule_names_a_module_that_exists`）。死码守卫的原始报错：`ErrorCode::ALL lists codes no failure can produce: ["youtube_api","youtube_auth"]`。收拢后全量 `cargo nextest run --all-features` 2216 passed / 6 slow / 1 skipped，`just fast` 全绿（含 fmt / clippy -D warnings / typos / `check-invariants` 66 条 / `check-actions` / `mutants.sh --selftest` 9 场景），`./scripts/check-gates.sh` 10 道门禁一致，`./scripts/lint-docs.sh --changed` 5 份文档 0 issues。

**边界：** 负向自证只证明「这条规则此刻会红」，证明不了它**充分**（漏禁一个模块它不会提醒）；`module_boundaries` 是源码文本扇描，只认 `crate::` 前缀，`super::` 与 re-export 能绕过。`invariants.toml` 同样只证明「凭据存在、符号在、门禁挂在 check 上」，不证明守卫不空壳——本轮 id=61–66 六条新登记的可信度靠的是守卫自带的可视自测与负向探针，不是登记表本身。

**可迁移的部分：** 任何「注释 / 文档指向一个具名工件」的写法，都要先问一句：「有没有工具会因为那个工件不存在而变红？」没有，这句话就是负债——它比不写更坏，因为它会让下一个人以为隔离已经存在。同族的正向例子是 `every_classified_code_is_in_the_registry_and_vice_versa`：它把「登记了」和「能产生」做成双向对账，所以本轮那处死码不是被人看出来的，是机器逗出来的。

## 2026-12-14 凭据脱敏清单是整键相等匹配，新通道不补键名就等于没脱敏：`refresh_token` / `client_secret`

**现象：** 接 YouTube OAuth 时检查 `src/http_client.rs::SECRET_QUERY_KEYS`，发现表里只有 `accesstoken`（短效、5 分钟自愈），而 Google 长期有效的 `refresh_token` 与 `client_secret` 都不在列。也就是说：只要某个 URL 里带上它们（拼错、日志、`--json` 输出、用户复制贴进 issue），密钥会原样出现在那行文字里。更坑的是这张表的匹配是**整键相等，不是子串**，所以已有的 `secret` 盖不住 `client_secret`、`token` 盖不住 `refresh_token`——看上去表里「已经有 secret 了」，实际一个字符都没抹。

**根因：** 清单是 2026-12-13 那轮按**当时已存在的凭据种类**枚举出来的（前 15 个采自 Agent-Reach，`csrf` / `auth` 是本仓自己补的），它的正确性完全依赖「有人开新通道时记得回来补一行」，而**没有任何测试会因为漏补而红**。整键相等是**刻意**的（避免 `?refresh_rate=5` 这类正常参数被误伤），代价就是把「近义键名」的覆盖责任从匹配规则转给了人——这个取舍是对的，但它必须配套一条「新增凭据即新增键名」的纪律，否则它是一个只包已知形状的清单。

**修复：** ① 清单补 `refreshtoken` / `clientsecret`，并在常量上方写清「匹配是整键相等不是子串」与为什么。② 新测试 `long_lived_credentials_are_scrubbed_too` 用**一对正反钉**：`?refresh_token=1//a-b&client_secret=GOCSPX-c` 必须变 `***`，而 `?refresh=1&secretless=1` 必须**不动**——只测正例的话，有人把匹配放宽成 `contains` 也能绿，而那会把 `?refresh_rate=5` 抹成星号。③ YouTube 侧三条泄露路径各自钉住：`refresh_puts_the_credentials_in_the_body_never_the_url`（请求行必须是 `POST /token` 且行内无令牌值）、`debug_never_prints_the_secret_fields` + `a_short_client_id_is_fully_masked`（`Debug` 与 `redacted()` 遮值，client_id 只露前 8 位辨认项目）、`saved_token_file_round_trips_at_mode_600`（`~/.config/moonpub/youtube-oauth.json` 必须 0600）；错误体预览走 `the_failure_body_is_scrubbed`。

**防复发：** 把「新增一个平台的凭据」当成一次**清单变更**而不是一次局部改动：新通道的第一件事是回答「它的密钥键名在不在 `SECRET_QUERY_KEYS` 里」，并把答案写进该通道的不变量条目（本轮登记在 `invariants.toml` id=64，`docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的 youtube 小节也逐条点名）。新增正钉必须配反钉；平台相关的断言（0600）只包那**一条**而不是整个守卫——`#[cfg(unix)]` 挂在 `fn` 上方会被 `check-invariants` 判成「永不运行」。

**证据：** `src/http_client.rs` 的 `SECRET_QUERY_KEYS` 与 `long_lived_credentials_are_scrubbed_too`；`src/youtube/auth.rs` 与 `src/youtube/api.rs` 的对应断言；`just fast` 全绿（含 66 条不变量对齐）。本轮**没有**用真实 Google 凭据跑过任何请求，全部断言在本地 mock 与构造文本上完成。

**边界：** 清单仍需人工补——没有任何机器判据能说「这张表已经盖住了全部会碰到的凭据」；反钉只能防「放宽成子串」，防不了「出现了一个全新键名」。Windows 上令牌文件权限继承 ACL、靠路径在用户目录内，本轮未测。

**可迁移的部分：** 任何「已知坏样本清单」（脱敏键名、敏感词、被拒的扩展名、风控域名）都有一份隐含假设：世界不会长出新形状。清单必须与「新增一类输入」这个动作绑在同一个检查点里，否则它只在历史上成立。同族的前车是本文 2026-12-14「新增错误码必须同时补一条能产生它的失败样本」那条——同样是「登记动作」与「事实来源」分头生长。

## 2026-12-15 手工 check 全绿而 `taplo-format` 钩子连红两次：pre-commit 跑的是**暂存内容**，不是工作区内容

**现象：** 合并 `origin/main` 后 8 处冲突全部解完并 `git add`，`git diff --name-only --diff-filter=U` 为空、`git grep` 零冲突标记，`taplo fmt --option reorder_keys=true --check invariants.toml` 在工作区手工跑 `rc=0`。但 `git commit` 连续两次被 `taplo-format` 拦下，报 `the file is not properly formatted path=".../invariants.toml"`。更迷惑的是同一条命令换两种文件顺序手工跑都是绿的，钩子里那份文件列表却把 `invariants.toml` 排在前面——一开始我把怀疑放在「多文件一起 check 会互相污染」和「基线本来就不合规」上，两条都是错的（`git show HEAD:invariants.toml` 与 `git show origin/main:invariants.toml` 单独 check 都 `rc=0`）。

**根因：** 三条独立事实叠在一起。① 编辑工具给 TOML 追加块时顺手把**全文**多行数组的元素缩进从仓库口径的 2 空格重排成 4 空格——`git diff --stat invariants.toml` 报 `119 insertions / 119 deletions`，而本轮语义改动只有抬号那几行；② 那份 4 空格的树被 `git add` 进了暂存区，此后工作区又被 taplo 写模式规范化回 2 空格，**但没有重新 `git add`**，于是暂存区与工作区对同一个文件持有两种内容；③ pre-commit 默认 `stash: true`，跑钩子前先把**未暂存**改动 stash 走（失败日志末尾那行 `[INFO] Restored changes from ~/.cache/pre-commit/patch1797301175-73723.` 就是它做过替换的直接证据），所以钩子看到的是暂存区那份 4 空格版本。两边都没算错：我 check 的是工作区，钩子 check 的是暂存区。

**修复：** 先证明两者只差空白再动暂存区：`diff <(git show :invariants.toml | sed 's/^[[:space:]]*//') <(sed 's/^[[:space:]]*//' invariants.toml)` 零输出（去前导空格后逐行相同，119 对 119 全是缩进），确认没有「工作区顺手改了语义」的风险后 `git add invariants.toml`，第三次提交全钩子通过（`46b85d1`）。不手工 sed 缩进（判据本身就是 formatter），也不用 `--no-verify` 换绿灯。

**防复发：** ① 解完受格式门禁约束的文件冲突后，收尾顺序固定为「写模式格式化 → `git add` → `git diff --name-only` 必须为空 → 才 commit」，那条空输出就是「工作区 == 暂存区」的证明，比任何一次 `--check` 都便宜。② 只要出现「我手工验过是绿的、钩子却红」，第一动作是比对**暂存内容与工作区内容**（`git diff --name-only`、`git show :<file>`），而不是先怀疑基线或工具串扰——`[INFO] Restored changes from ...patch...` 这行日志出现，就等于宣告钩子看的不是你现在改的那棵树。③ 这条不限于 taplo：pre-commit stash 的是未暂存改动，所以 `cargo fmt --all` / `cargo clippy` 这类全仓库钩子同样在暂存内容的树上跑。④ 归一与 `git add` 不是原子的：本轮实测 `taplo fmt` 写模式与 `--check` 双双 `rc=0` 之后，编辑器缓冲区又把整份 4 空格重排刷回了磁盘（`git diff --numstat invariants.toml` 从 `11 / 0` 变回 `191 / 180`，而 `-w` 仍是 `11 / 0`）。所以复核要跑两次：`git add` 之后核 `git diff --name-only` 为空，commit 之前再核一次 `git show :invariants.toml | grep -c '^    "'` 得 0。更坏的一种是格式化器直接把字符串拦腰打断（丢收尾引号与换行 → 整个 `why` 吞到下一个 `title = "`），于是 `taplo` 报的是 `invalid TOML` 而不是「没对齐」——只能手工补那一个引号，别指望格式化工具自己修好语法。

**证据：** 两次失败的钩子输出（`ERROR taplo:format_files: the file is not properly formatted`，文件列表 `total=2`）；`git diff --stat invariants.toml` = `119 insertions(+), 119 deletions(-)`；去空白逐行 diff 零命中；`git show HEAD:invariants.toml` 与 `git show origin/main:invariants.toml` 单独 `taplo --check` 均 `rc=0`；提交 `46b85d1` 的钩子记录里 `taplo-format.....Passed`。

**边界：** 它只证明「钩子与手工验的不是同一份内容」这一类失败可这样定位；证明不了工作区那份一定是更好的那份（本例恰好是，因为 2 空格是 `.editorconfig` 与既有提交的口径）。反向情形同样存在：若未暂存的改动才是坏的，钩子会给你绿的假象——所以顺序里那条 `git diff --name-only` 为空才是关键，不是 taplo 绿。

**可迁移的部分：** 任何「有两份内容状态」的工具链（pre-commit、`git stash` 后跑的检查、lint 的 `--fix` 与被提交内容、格式化写模式与 `--check`）都要先问一句：「它读的是哪棵树？」。同族的前车是本文 2026-12-13 那批「所有 nextest 数字都是混合工作区树的数字，不是某棵提交树的证据」——同一件事的另一个方向：数字绿不绿，取决于量的是哪个状态，而不是量具准不准。

## 2026-12-16 真机补齐抖音发布链路：CDP 点空也返回 `is_ok`，滚到视口外、等弹窗动画、话题被剥掉后静默丢失

**现象：** 把 `douyin-publish` 从骨架补成真机链路（`src/douyin_publish.rs`）时，五类静默失败轮流出现，每一类在日志里都显示成功或根本没日志：① 页面高 1665px、视口 900px，「选择音乐 / 关联热点」在首屏外，`scrollIntoView()` 后同帧取到旧坐标，`page.click(Point)` 返回 `is_ok()` 却点在屏幕外；② 自主声明点「确定」后立即继续，下一次点「选择音乐」被关闭中的弹窗遮罩吞掉；③ 封面点「确定」后按钮转圈（平台异步处理），900ms 后仍在「设置封面」页，代码却按 `still_in_cover` 反过来打印了「已退出」；④ `strip_tag_line` 把正文末尾的 `#话题` 行剥掉、改由 `confirm_topic` 逐个联想成真标签，但 `confirm_topic` 只认 `[contenteditable=true][data-placeholder*="描述"]`——真机编辑器没有该属性，focus 失败直接 `return`，5 个话题全部丢失且没有任何输出；⑤ 图片上传偶发「01.jpg 上传失败，重新上传」，原 `wait_upload_done` 不等失败重试，等满 120s 还报「可能未完成」继续往下点发布。

**根因：** 都是把「调用没报错」当成「效果已发生」。CDP 坐标点击不校验命中目标（点空、点到遮罩都 `is_ok()`）；`scrollIntoView` 在平滑滚动/异步布局下同帧 `getBoundingClientRect()` 还是旧值；声明弹窗关闭、封面保存、图片上传都是异步状态迁移，没有轮询「出现目标控件 / 离开旧页 / 正向完成标志」；剥离与补回分在两条路径上，补回失败没有可见日志也没有回填。另有两个真机事实与探查假设不符：歌名行是 `div[class*='song-name']` 不是 `span`；热点输入框要在点开「点击输入热点词」占位文案后才渲染。

**修复：** ① 文件里所有 `scrollIntoView` 统一 `behavior:'instant'`（`click_exact_visible_text_in` / `click_first_visible_text` / 发布按钮定位 / 抽屉与下拉）；② 声明确认后 `sleep_ms(900)` 等动画，`set_music` 对「选择音乐」入口最多点两次并轮询抽屉搜索框；③ `set_cover` 点确定后轮询最多 20s 等离开「设置封面」页，仍卡住才点取消并复验，按真实结果打印「已确定 / 仍在设置封面页」；④ `confirm_topic` 改用 `focus_body_editor_js(BODY_SELECTORS)` 按 `fill_first` 相同候选优先级定位编辑器，分两步输入 `#` 与话题名并轮询候选 `TOPIC_SUGGESTION_SELECTOR`，focus 失败也打印；⑤ 新增 `upload_progress_done` 纯函数（`已添加N张图片` 或 `继续添加`，且不能含 `上传失败`）与 `upload_with_retry`（失败点「重新上传」最多 2 次），未完成直接返回 `Err` 不点发布；⑥ 音乐/热点/合集/声明/封面做成软失败并打印结果，环境变量用 `env_or` 覆盖（`MOONPUB_DOUYIN_MUSIC` / `MOONPUB_DOUYIN_HOT_TOPIC` / `MOONPUB_DOUYIN_COLLECTION`）。

**防复发：** 坐标点击后必须断言状态已迁移（离开旧页 / 出现目标控件 / 正向完成标志），不能把 `page.click` 的 `is_ok()` 当成功；`scrollIntoView` 后立即取坐标一律加 `behavior:'instant'`；异步保存/上传/弹窗关闭必须轮询可观测标志；「剥离 + 补回」这类两段式改写，补回失败要有日志且有回退，不能让中间态悄悄落盘；真机探查结论写进常量/测试（`focus_body_editor_js`、`upload_progress_done`、`music_hot_topic_and_collection_constants_are_real_device_values`）。

**证据：** 2026-12-16 真机：内容管理页作品数 4→5，最新「Rust 跑通 Aleo ZK 交易上链」2026-12-16 00:50 审核中（截图 `<包>/publish-log/05_verify_content.png`）；回执 `execution` 仍 `package_ready`（不虚报 `Published`）；自主声明「内容为个人观点或见解」、音乐「科技感纯音乐」、封面第一张、热点 `Web3` 无匹配清空留空、合集保持「不选择合集」（账号暂无合集）；修复后 `--execute`（停发布前）5 个话题打印「已成标签」（`02_after_body.png` 可见正文含 #Aleo #Rust #snarkVM #零知识证明 #Web3）；`check-clean` 2031 个生产函数 / 40 笔债，16 个抖音单测通过，合并 `origin/main`（`471491f`）后全量 `nextest` 2425 passed / 2 skipped。**诚实边界**：00:50 那次真发在 `confirm_topic` 修复前，已公开作品当前没有话题标签（未重发/未改），修复只经下一轮 `--execute` 验证；热点库与合集选项取决于账号状态，本账号当前都没有可选项。

## 2026-12-16 抖音标题超过 20 字符：包只标 `title_within_local_limit=false` 却仍 `passed=true`，真机被「标题内容仅支持20 个字符」挡下

**现象：** 用户反馈抖音图文编辑器提示「标题内容仅支持20 个字符」。查 `douyin-package` 的 `checks.json`：标题超 20 字时只写 `title_within_local_limit: false` 与 `title_limit_source: third_party_intersection_not_douyin_official`，而 `passed` 只由禁词命中决定，仍然为 `true`；`douyin-publish` 的 `plan_from_package` 也只校验标题非空/非占位，于是照样开浏览器、上传图片、填表，直到平台拒绝才发现标题超长。

**根因：** 把「已记录的风险」当成了「已生效的门禁」。标题上限当时是第三方口径交集（来源标了 `not_douyin_official`），所以只做提示字段；但 `passed` 没有把该提示纳入，发布侧也没有独立校验，形成「包说 `passed=true`、发布只认 `passed=true`、平台最后说不」的三方缝隙。平台提示本身已是官方实测证据，口径应当从第三方提示升级为硬约束。

**修复：** ① `src/douyin_package.rs`：`TITLE_PLATFORM_LIMIT = 20`（注释记录 2026-12-16 编辑器提示），`title_chars > 20` 判 `passed=false`，`checks.json` 新增 `title_limit`，`title_limit_source` 改为 `douyin_editor_prompt_2026_12_16_title_content_only_supports_20_chars`，README 人工清单加「标题不超过 20 个字符」一项；② `src/douyin_publish.rs`：`plan_from_package` 按 `chars().count()` 独立拒绝超过 20 字符的标题（错误文案带平台原话与当前字数），在开浏览器前拦住；旧包 `checks.passed` 可能仍为 true，靠这道发布侧闸兜底；③ **不静默截断、不替用户改标题**（改标题是语义判断）。正文 1000 / 话题 5 仍是第三方交集口径，不跟着冒充平台数字。

**防复发：** 一个 `checks.json` 字段如果写了却不让 `passed` 或下游拒绝会变红，它就只是注释——要么进硬闸，要么别写成检查项；下游消费方对关键约束要独立复核，不能只信上游 `passed`（旧包兼容性也靠它）；来源标注从 `third_party_*` 变实测后要同步改 `*_source`，别留过期口径。

**证据：** `douyin_package::tests::title_over_20_chars_fails_the_package_gate_and_20_is_allowed`（20 汉字 `passed=true` / 21 汉字 `passed=false`）、`douyin_publish::tests::plan_gate_rejects_title_over_20_chars_and_allows_exactly_20`（20 过 / 21 拒且错误含 20 与 21）；原禁词测试标题缩短到 15 字符以免被标题上限混淆（仍 `passed=false` 且只命中 `https://`）；抖音模块 22 个单测通过。

## 2026-12-16 抖音音乐写死「科技感纯音乐」：同一首歌配所有内容，年夜饭也成了科技感

**现象：** 同步 3 篇已发小红书笔记到抖音时，前两篇《人的性格的影响性是永远的》《写号必备的4个工具站》都打印「音乐：已选『科技感纯音乐』」；用户随即指出「音乐应该根据内容来 或者选择热门音乐」。第三篇《除夕灯下，一桌年夜饭》若沿用同一首，与内容明显不符。

**根因：** 把 2026-12-15 用户一次选择（「科技感纯音乐」）提升为 `douyin_publish.rs` 的全局常量 `MUSIC_QUERY`，所有内容共用。音乐匹配是语义判断，属于模型/人，落在代码默认值上就是替所有内容乱定性；包 manifest 也没有字段承载「这篇该配什么音乐」。

**修复：** ① 删除 `MUSIC_QUERY`；`douyin-package` 新增 `--music <关键词>`，经 `normalize_music` 去空白后写进 `manifest.music`（离线、可审阅）；② `DouyinPlan.music` 从 `manifest.music` 读取，`MOONPUB_DOUYIN_MUSIC` 可覆盖；③ `set_music(page, music)` 有词就搜匹配歌名；为空或 20s 搜不到则清空受控搜索框退回抽屉默认/热门列表，`first_visible_music` 取第一首可见歌名，再没有才留空；拆 `open_music_drawer` / `use_music_result` 控函数体量；④ `Command::DouyinPackage` 的 arm 搬进 `run_douyin_package_command`，`app.rs::run` 行数由 1011 降到 976 并同步 `clean.toml`；⑤ help / README / COMMANDS / 架构文档同步。

**防复发：** 用户的一次性内容偏好不能升级为全局常量；语义选择必须显式随内容/包传入，程序只负责查找、执行和兜底；兜底也要点真实可观测列表并打印最终选了哪首（不能悄悄空着）；新增 CLI 参数要同步 parser、help、COMMANDS 与测试。

**证据：** 抖音模块 24 个单测（含新增 `content_music_query_is_carried_in_manifest`、`plan_carries_content_music_from_manifest`），全量 `nextest` 2477 passed / 2 skipped；2026-12-16 真机：三篇同步发布后内容管理页作品数 5→8——11:11《人的性格的影响性是永远的》、11:12《写号必备的4个工具站》（两条在改为按内容选音乐前，用的旧固定词）、11:18《除夕灯下，一桌年夜饭》用 `--music 春节` 打印「音乐：已选『春节』」（截图 `/tmp/douyin-sync/{personality,tools,chuxi}-pkg/publish-log/05_verify_content.png`）。**诚实边界**：内容→音乐关键词仍需人/模型按语义选，程序不理解内容；「默认/热门第一首」依赖平台抽屉当时排序，未做长期稳定性验证；前两条已公开作品的音乐仍是「科技感纯音乐」，未修改或重发。

## 2026-12-16 `IFS=$'\t' read` 会折叠前导空字段：零命中审计因此返回「0 条，全都命中」并退 0

**现象：** 给 `.cargo/mutants.toml` 写了一道新门禁 `./scripts/mutants.sh --audit-exclusions`（同一条 regex 加与不加 `cargo mutants --list --no-config -E` 的条数差，零命中即红）。`--selftest` 里专门有一条「探测失败时 `hits` 是空串」的合成场景，它没按预期变红，而是报 `exclude_re 审计：0 条（基线 100）——命中 0 / 死条目 0 / 在途 0 / 过期声明 0` 加一句「每一条都还在匹配东西」，退出码 **0**。一张什么都没数到的表，给出了与「全部命中」完全同形的输出。

**根因：** counts 文件用制表符分隔，而 **tab 属于 IFS 空白字符**：`IFS=$'\t' read -r hits pending re` 读一行 `\t0\tx.rs:1:1: a` 时不产生空的首字段，而是把前导空白连同连续分隔符一起吃掉，得到 hits=`0`、pending=`x.rs:1:1: a`、re=**空**。下一句 `[ -n "$re" ] || continue` 于是静默跳过该行。两个独立事实叠在一起才变成假绿：折叠（把「探测失败」伪装成「一条都没有」）+ 静默跳过（把「一条都没有」伪装成「审完了且全命中」）。同一个洞在 2026-12-14 那条「四个 0 字节 .txt = 全部被抓住」里已经以另一种形式出现过：**空集不是通过，是根本没测**。

**修复：** ① 分隔符换成非空白的 0x1f（unit separator），空字段才活得下来；② 补三道各自分诊的守卫：`hits` 非数字 → 5（探测挂了）、`total == 0` → 5（整表为空不是通过）、行残缺（缺 regex）→ 5 而不许 `continue`；③ 「基线为 0」与「所有排除都失效」必须分开（前者是工具/构建坏了 → 5，后者才是表的问题 → 1）；④ 自测样本也用真分隔符写：如果自测与实现共用同一个错误约定，它只能证明「两边一致」，证不了约定本身对。

**防复发：** ① **凡是 `IFS=<单个字符> read` 解自己生成的行，那个字符不能是空白**（tab / 空格 / 换行）；需要「字段可以是空串」的约定，就只能用 0x1f 或 0x1c 这类非空白控制符。② 任何形如「计数 → 分类 → 无异常则绿」的审计，必须先断言**计数本身非零**再读分类结果；`[ -n "$x" ] || continue` 这种「脏数据直接跳过」在审计器里永远是错的，它把残缺变成沉默。③ 写完新门禁先别拿「自测绿」当结论：把守卫逐个改坏，确认**它自己**会红（本轮六条注入，其中「tab 分隔符」单独注入不红——因为它会被「行残缺」守卫兜住，这种「注进去仍红」要当设计上的纵深读，别误判成工具坏了）。④ 注入器要字面匹配 + 断言命中次数：本文件里 `if [ "$total" -eq 0 ]; then` 完全同形地出现两次（`_audit_probe_to` 与 `audit_verdict_from`），正则式注入会静默只改第一处，把「已验证」变成空话。

**证据：** 树 `b79326c`（首轮）；rebase 到 `7b65397` 后复跑仍全绿，下列数字取复跑值。`./scripts/mutants.sh --selftest` → 18 个场景全绿（原 9 个 `verdict_from` + 9 个审计判读与解析）；注入回验六条全部「自测当场红且红在预期场景上」（删空表守卫 / tab+静默跳过+无空表守卫三处一起改才复现修复前形状 / 放宽 `dead`+`stale` 判红 / 去掉残缺行 `rc=5` / 去掉基线为 0 的分诊 / 把过期声明降级为命中）。真实表层三条：`ai\.rs:647:15` 漂到 `947:15` → `--audit-exclusions` rc=1 并报死条目；给一条活条目加 `@mutants-pending` → rc=1 并报过期声明（hits=2）；还原 → rc=0（36 条 / 基线 10232 / 命中 35 / 在途 1）。耗时不写进门禁理由：本轮 73.9 秒取自 12 核、load 15 分钟 25.03 的机器（三个 rustc 满载，别的会话在跑变异），首轮那个 29.7 秒同样是污染读数，两者都作废；成本按结构量算是 37 轮 `--list`，每轮不编译。`/bin/bash` 3.2.57 下同一自测仍 rc=0，`tests/shell_portability.rs` 三条全绿。同一轮顺带修回一个格式污染：工具有意只插 4 行注释到 `.cargo/mutants.toml`，`git diff --stat` 却报 `+334/-330`（全文数组缩进被从仓库口径 2 空格重排成 4 空格），`taplo fmt --option reorder_keys=true --check` 当场红；靠 `git diff -w` 证明差量是纯空白后回退——口径同 2026-12-15 那条，但**发生在受 taplo 写模式兼管的登记表上**，收尾顺序必须是「写模式格式化 → `--check` → `git diff --stat` 只剩预期行」。

**边界：** 本门禁只证明「每条 `exclude_re` 至少还能匹配到一个变异体」，不证明那条排除的理由仍然成立（坐标还在、前提已被改掉的形状它抓不到，那仍靠条目自带的失效条件与 `excluded_equivalent_mutants_keep_their_premises` 类测试）；也不覆盖 `exclude_globs`。它进的是「真实跑之前的预检」与 `mutants-selftest`（秒级），而不是变异轮本身。

## 2026-12-16 OAuth `state` 用 `SystemTime` 纳秒撞上同一时钟 tick：`state_is_not_repeatable` 偶发失败，防重放语义也一起变弱

**现象：** 全量 `cargo nextest run --all-features` 在 `--lib` 变异基线里偶发红在 `youtube::auth::tests::state_is_not_repeatable`，`assert_ne!(new_state(), new_state())` 左右都是同一条 `pid-nanos` 字符串；单独跑、重跑全量往往又是绿的。

**根因：** `src/youtube/auth.rs::new_state()` 只用 `std::process::id()` + `SystemTime::now().duration_since(UNIX_EPOCH).as_nanos()`。macOS 的 `SystemTime` 时钟粒度不够细，同一 tick 内连续调用可以拿到相同纳秒，于是同一进程里两次生成的 `state` 完全相同。这不只是测试 flake：`state` 的作用是「这次回调对应这次授权」，重复就意味着上一轮残留标签页回敲的旧 `code` 可能被当成本轮回调接受。

**修复：** `new_state()` 增加 `static COUNTER: AtomicU64`，用 `fetch_add(1, Ordering::Relaxed)` 取进程内序号，返回 `{pid:x}-{nanos:x}-{seq:x}` 三段格式；仍不引入密码学随机（真正的凭据交换还要 `client_secret`），时间戳 + pid 主键不变，计数器只兜同一 tick 内重复。`unique_path` 测试 helper 只把它当目录后缀，不受三段格式影响。

**防复发：** ① 「时间戳够唯一」只在时钟粒度和调用间隔都确定时才成立，进程内去重标识（含临时路径后缀）要配一个原子计数或 `tempfile` 之类真唯一源；② 凡是断言「两次调用结果不同」的测试，只调两次只覆盖调用间隔大于时钟粒度的那条路径，应改成一次批量生成 N 个后断言集合大小等于 N（本轮 `state_is_not_repeatable` 补 256 次 `HashSet` 唯一性）。

**证据：** `src/youtube/auth.rs`；`env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run --all-features --lib -E 'test(youtube::auth)'` 27 passed（含 `state_is_not_repeatable`）；全量 `cargo nextest run --all-features` 2481 passed / 2 skipped；`cargo fmt --all -- --check` 通过、严格 clippy 无 warning、`./scripts/check-clean.sh` 2126 个生产函数 / 40 笔债、`./scripts/check-invariants.sh` 74 条、`./scripts/check-gates.sh` 11 道一致、`./scripts/lint-docs.sh --changed` 0 issues。边界：state 仍非密码学随机，只保证进程内唯一；未做真实 Google OAuth 回调验证。

## 2026-12-16 机器可读输出没有契约：按猜的键名解析 `landed-check --json`，读出「0 个分支 = 没有积压」

**现象：** 用 `landed-check --json` 做一次改名前后的行为等价对照，解析脚本按 `total branches` / `verdict` 取值，得到 `total branches: 0`、`verdict tally: {}`，于是几乎认定「这个工具对 123 个分支一个都没判出来、大概是恒真的」。真实输出里数据一直都在：顶层键是 `base` / `backlog` / `skipped` / `rows`，`rows` 一个不少。同一个前提错误还往反方向走了一次：带着「这里有个 typos 红灯」的结论去改了无辜的代码（见根因段与证据段）。

**根因：** 两件不同的事，同一个根：**没有可复算的契约，就只能靠猜，而猜错在这里不报错**。① `--json` 的形状只存在于 `run()` 里的一段字符串拼接，`HELP` 只写「输出机器可读结果」，没有列键名；`src/bin/landed-check.rs` 有 0 个 `#[test]`，`--selftest` 的 8 个场景全在验判定逻辑，没有一条验输出形状。消费者按不存在的键解析得到空集合，而空集合在这个工具上的语义恰好是「没有积压」——静默假绿，不是崩溃。② 上一轮记下的「typos 红灯」没有被复现就当成事实：本机 `typos-cli 1.52.2` 与 pre-commit 钉的 `v1.47.2` 都不把 `typ` 判成错拼（先用一个故意写错的英文词校准过：真命中才是 rc=2，非法参数是 rc=64），全仓 `typos` 在 main 尖上 rc=0。

**修复：** ① 把 JSON 拼接抽成 `json_report()`，`backlog` 抽成 `backlog_count()`，`run()` 的退出码与 `--json` 里的数字从此共用同一次计数；`HELP` 逐键列出形状与 `state` 的六个取值，并写明「读不存在的键会得到空 rows，那是假的『没有积压』」。② `--selftest` 增加场景 9：钉顶层键、每行六键齐全、`backlog` 必须是数出来的、空表整串逐字相等、分支名里的 `"` 与 `\` 必须转义、六个状态标签逐字不变（守卫本体后来因形态棘轮单独成 `selftest_json_contract`，见同日下一条）。③ 那个不存在的 typos 红灯就地撤销，改成 `obj_type` 的 rename 一步没有进仓（改名前后 JSON 的 md5 全等本来可以证明它无害，但「无害」不是改它的理由）。

**防复发：** ① 任何自称「机器可读」的输出，键名要么进 schema（`src/protocol`），要么由一条守卫钉住，二者必居其一——只在代码里拼接等于没有契约。② 写消费者之前先问「帮助文本能不能列出键名」；列不出来就先补契约，不要用猜的键名跑出一个空结果当结论。③ 空结果是危险值不是失败值：解析类脚本必须能对账（本轮的防线是 `rows` 长度 == 分支数、`backlog` == 数出来的条数，键名猜错当场显形）。④ **跨窗口/摘要里带下来的「已实测红灯」一律先复现再动手**，工具退出码先用一个已知输入校准（故意写错的英文词让 typos rc=2，非法参数让它 rc=64），并确认跑的是哪个版本——同一个 `.cargo/mutants.toml` 在 cargo-deny 0.22 与 0.19 下结论都相反，工具版本同理。

**证据：** `src/bin/landed-check.rs::json_report` / `::backlog_count` / `HELP` / selftest 场景 9。注入回验四条全部红在场景 9，还原后 9 场景 rc=0：顶层键 `skipped` 改名 → 3 行红；`backlog` 写死 `"0"` → 1 行红；删掉裸引号的转义臂 → 2 行红，且输出里分支名退化成 `"branch":"a"b\\c"`（会击穿 JSON）；状态标签改成 `LANDED(blobs)` → 1 行红。行为等价用真实仓库 A/B：`landed-check --base origin/main --json` 在重构前后两个二进制上输出 md5 相同（`bf3ae949c60ded0d62543d0e1a9c0a15`，123 行；`backlog` 具体几条会随 main 前移变化，不引用为不变量）。typos 侧的复算方式：往一个临时文件里写一个故意拼错的英文词，`typos <file>` → rc=2；同一命令换成非法参数 → rc=64（探针词不在本文复现字面量：它是真错拼，写进这份证据会被同一个钩子拦下，而把它加进 `_typos.toml` 等于永久放开这个错拼——`THM` 那条预言的「记录误伤的文档自身也要写出该 token」在这里恰好不成立，因为那两个词本身就是该被拦的）；`git show origin/main:src/bin/landed-check.rs | grep -c '\btyp\b'` → 2，而 `typos src/bin/landed-check.rs` 在同一份内容上 rc=0。`cargo nextest run --all-features` 在 f808bcc 那棵树上 2481 passed / 2 skipped（在合过四次 `origin/main` 的树 `d37557e` 上是 2523 passed / 2 skipped，见同日下一条）。

**边界：** 场景 9 只保证 `--json` 的键名、取值与转义不改，不保证判定本身充分（那仍靠原有 8 个场景和它们的变异探测）；这份 JSON 依旧不挂 `src/protocol`，它是仓库巡检的本地输出。typos 那条的边界是词典本身：`typ` 在 1.47.2 / 1.52.2 下都不红，不等于将来某个版本不红——真要防的是「把未复现的红灯写进依据」，不是这一个词。

## 2026-12-16 PR 的 CI 红在 `check-clean`：本地跑的是「我记得的门禁」，CI 跑的是 workflow 里写的门禁

**现象：** PR #449 给 `landed-check --json` 补形状守卫，本地 fmt / clippy / nextest / invariants / gates / typos / lint-docs 全绿，推上去 `test` job 却红在第 13 步 `Code shape ratchet respected`（`./scripts/check-clean.sh`）。这一步本地从来没跑过，所以上一句「全部门禁通过」是自述不是实测。

**根因：** 按记忆列门禁清单，而不是按 CI 真跑的清单。`clean.toml` 的棘轮要求「实测 == 账面」，而本轮改动恰好在这两条上都漂了：新增的场景 9 塞在原 `selftest` 里（324 → 420 行），同时抽 `json_report` 又让 `run` 降了（104 → 74 行）——两个方向都算账实不符。`check-clean` 不在那份凭记忆写出的命令串里，但它在 `just fast` / `just check` / `.github/workflows/build.yml` 里全都在。

**修复：** ① 把场景 9 的守卫本体抽成 `selftest_json_contract()`（99 行，在 100 行预算内），`selftest` 回到 325 行 = 原 324 行 + 一行调用，账面按 `--bless` 同步；② `run` 实测 74 已在预算内，那笔债直接销掉（在册 39 → 38 笔）；③ `--bless` 顺手把上游 `src/douyin_package.rs::build_package` 那行按 key 排序搬到了新位置——那不是本轮改动，手工挪回原位，只留自己的三处 diff。

**防复发：** ① 交付前的清单从 workflow 文件里取，不从记忆里取：`sed -n '/^  test:/,/^  [a-z][a-z-]*:/p' .github/workflows/build.yml | grep -E '^\s+run:'`，或直接 `just check`。② 只要改动会碰函数长度（新增 selftest 场景、抽函数），`./scripts/check-clean.sh` 就是改完立刻跑的那一步，不等 CI 告诉你。③ 账面数字只能由 `--bless` 写，不能手抄；跑完必 `git diff clean.toml` 逐行确认没夹带别人的行。

**证据：** 修后本地逐条复跑 CI `test` job 的 13 个 run 步骤（清单从 `.github/workflows/build.yml` 抽，含 `Build Obsidian plugin`）：fmt / clippy / `nextest` = 2523 passed + 2 skipped / invariants（74 条，auto 73 / manual 1） / clean（2180 个生产函数、在册 38 笔） / gates（11 道） / actions / `xhs-evidence --selftest` / `mutants --selftest` / check-commits / lint-docs（3 files、0 issues） / `cargo audit` 均 rc=0——这组数字绑定树 `d37557e`（合了四次 `origin/main`，尖 `4f3cc36`）；往后再合上游只会让 nextest 与生产函数数随上游内容漂移，不构成守卫变化，所以引用时连树号一起看。上一轮那句「cargo-audit 未安装」是 `grep -c` 零命中 exit 1 触发 `||` 分支的假信号，audit 本体 rc=0。结构搬运的行为等价另有两条 A/B：`--base origin/main --json` 在拆分前后两个二进制上 md5 相同（`1223367413f46826b740f85dd69f427a`，126 行，base `05d487b`）；注入回验 4/4 仍红在场景 9（跑在 `b0ad7e2` 树上，`src/bin/landed-check.rs` 到 `d37557e` 逐字节未变），且本轮把注入 harness 从 Python 迁到 Rust（两版输出逐字节相同后删掉旧副本）。

**边界：** `check-clean` 只管函数形态，它的红与绿都不构成对守卫充分性的判断；`selftest` 账面从 324 涨到 325 是真实多出的一行调用，不是把数字改大遮问题——真要降回去得把前 8 个场景也逐个拆出去，那是一轮独立的改动。另：行序不参与审计（`reconcile` 只看 key 存在与数值），所以挪回 `douyin_package` 那行不会让门禁红。

## 2026-12-16 账本表头那句「N 笔」是注释，合并后过期了没人发现：棘轮数得到行、数不到自述

**现象：** PR #449 squash 落到 main（`374baa2`）后回查账本：`clean.toml` 表头写「历史债清单（38 笔）」，`grep -c '^\[\[debt\]\]' clean.toml` 却是 **37**。跨版本核对：`05d487b` / `447c6af` / `4f3cc36` 都是 39/39，`3dfe0e5` 是 38/38，到 `374baa2` 变成 37 行 / 表头 38。而 `./scripts/check-clean.sh` 在这份账本上 **rc=0**——一张会说谎的自述全绿通过，且说谎的那一行正是当初为了「这个数字不是手抄」而让 `--bless` 写进去的。

**根因：** 表头那句是 TOML 注释，不是字段，`load_table` / `reconcile` 只比 `[[debt]]` 条目与实测，对它完全看不见。单侧永远自洽（`--bless` 每次都按实测重写整份表含表头），但**两份各自 bless 的账本合并时两个方向不一样**：两侧各自删掉的 `[[debt]]` 块在合并结果里只留一份（行数一起减），而两侧相同的表头行 git 认为零冲突、也只留一份——于是那一行指向的是合并前的笔数。上游前进越快，这个形状越常见：#449 一共合了五次 `origin/main`。

**修复：** `check()` 新增 `header_count_problems()`，规则只有一条：**带了表头就必须等于在册 `[[debt]]` 行数**。读法分三态（`HeaderCount::{Absent, Stated, Malformed}`）：缺表头放行（手写表可以不带，本轮不强制），括号里不是数字拒（读不出笔数的表头等于没有表头）。`--selftest` 加 3 个场景覆盖这三态；新场景放到独立的 `header_cases()` 里——加完三条 `cases()` 自己涨到 104 行、被同一条棘轮抓住，正好证明这道门禁也在管门禁自身，顺手把内部的 `mk` 闭包提升为 `mk_case`。另外用 `--bless` 把 main 的表头修成 37。

**防复发：** ① 只要改动会碰 `clean.toml`，合并 `origin/main` 后必跑 `./scripts/check-clean.sh`，红就 `--bless`；② `--bless` 会按 key 重排行（上一轮 #449 为了 diff 干净手工把 `douyin_package` 那行挪回了非排序位，本轮 bless 又把它排回去），接受规范顺序而不是再挪一次——用 `diff <(grep -v 历史债清单 旧 | sort) <(grep -v 历史债清单 新 | sort)` 证明只是顺序变了、账面内容一字未改，手工挪回只会让下一轮 bless 重排一遍；③ **凡把工具输出的计数写进活文档，都要问「加一个东西谁会记得改这里」**：`AGENTS.md` 里那句「`--selftest` 证明 16 个场景会红」已经漂了（与同日另一条「对外规模数字必须是门禁而非手抄」同一个病），改成「场景数以 `--selftest` 的输出为准」，不再抄数。

**证据：** 真实仓库复现红：修前的 main 尖 `374baa2` 上 `./scripts/check-clean.sh` → rc=1，报「clean.toml 表头写 38 笔、在册 [[debt]] 37 行」。修后：`--bless` 输出「37 笔在册超标，2186 个生产函数」，`git diff --stat clean.toml` = 6 insertions / 6 deletions（表头数字 1 行 + `douyin_package` 排序搬运），排序后行集 diff 为空、两边都是 37 行。注入回验跑在真实仓库上（`target/inject_header.rs`，target/ 下不进仓库，直接调 `./scripts/check-clean.sh`）：基线 rc=0；表头改大 1 → rc=1 命中「表头写 38 笔」；改小 1 → rc=1 命中「表头写 36 笔」；括号里换成非数字 → rc=1 命中「括号里不是数字」；整行删掉 → rc=0（不强制必须带表头）；结束逐字节还原相同。`--selftest` 现 17 个对账场景 + 2 个计数器反向场景全绿（条数由 `all.len()` 打印，不写死）。**变异测试扫出来的才是本轮最值钱的一条**：`./scripts/mutants.sh`（差量按共同祖先 `374baa2` 取）首轮 **18 个 = 抓住 6 / 存活 8 / 无法变异 4**，8 个存活同因——没有任何测试调用过 `check()`，而 `just clean` 只跑不带 `--selftest` 的那条，所以把 `check()` 换成恒空 `Ok(vec![])`，17 个合成场景一个都不会跑、门禁仍报绿。这不是等价变异，是可达性缺口，因此补测试而不是往 `.cargo/mutants.toml` 写 `exclude_re`：`selftest_scenarios_are_wired_and_actually_reach_check` 断 `header_cases()` 非空且两侧都有、`cases()` 真把它们接进去、`run_selftest()` 返回 0。重跑同一条命令：**18 个 = 抓住 14 / 存活 0 / 超时 0 / 无法变异 4**（`14+0+4=18` 等于 `mutants.out/mutants.json` 的计划数，`outcomes.json` 19 条含 1 条 baseline，`missed.txt` / `timeout.txt` 均 0 字节；取法 `jq -r '.outcomes[].summary' | sort | uniq -c` 与 `jq -r '.outcomes[] | select(.summary=="CaughtMutant") | .scenario.Mutant.name'`——本版本的字段叫 `summary`，不叫 `outcome`；首轮那 8 条坐标逐条出现在 Caught 名单里，不是只看脚本总结句）。全量门禁绑代码树 `9fbf027`：CI `test` job 的 13 个 run 步骤全 rc=0，`nextest` 2531 passed / 2 skipped、`check-clean` 2186 个生产函数 / 37 笔、`check-invariants` 74 条（auto 73 / manual 1）、`check-gates` 11 道、`lint-docs --changed` 4 files / 0 issues。**合并上游正好又跑了一遍真实场景**（树 `fc6f29a`，第二父 `12ba12b`）：`git merge origin/main` 在 `clean.toml` 上冲突，取上游再 `--bless` → 「35 笔在册超标，2233 个生产函数」，表头与行数同为 35（若手工拼两侧、表头会停在 37 而行数 35，正是本轮那条规则现在会拦下的形状），行集与上游 `sort` 后逐行相同，只差 `douyin_package::build_package` 一块按 key 换位；同一棵树 13 步复跑仍全 rc=0，`nextest` 2557 passed / 2 skipped、2233 函数 / 35 笔；变异测试也在合并树上重跑（差量 base `12ba12b`，仍 18 个）：抓住 14 / 存活 0 / 超时 0 / 无法变异 4，且 `missed.txt` / `timeout.txt` 仍 0 字节、首轮那 8 条坐标逐条回到 Caught 名单（取法同上，不看总结句）。

**边界：** 这条规则只保证「表头数字 == 行数」，不保证每一笔 `why` 合理、也不保证那笔债应该存在（那仍靠 reviewer 与棘轮本身的涨/降对账）。它是可绕的：删掉整行表头就闭嘴——所以它防的是「注释里写了数字却没人对账」这个形状，不是这一行本身；真要表头必须存在得再加一条 Absent 也拒，本轮不做，因为 `--bless` 写的表才有这一行，手写表没它不该红。另开了一个没堵的缺口：`--selftest` 本身不在 `just check` / CI 里跑（`Justfile` 的 `clean` 只调 `./scripts/check-clean.sh`，而 `check-gates.sh` 只校「这道门禁登记了自测」与「脚本支持 `--selftest` 标志」，不校它真的被运行），本轮只是把 `check-clean` 自己的自测接进了 nextest（那条测试会调 `run_selftest()`），`check-invariants` / `check-gates` / `check-actions` 的同类缺口未动。

## 2026-12-16 v0.4.54 合了发版 PR 却从未发出去：draft 躺了两天多 0 资产，`releases/latest` 停在上一版

**现象：** 2026-12-16 准备发版时，`gh release list` 里 `v0.4.54` 是 `Draft`、资产 0 个、`publishedAt=null`，`git ls-remote --tags origin refs/tags/v0.4.54` 为空，`releases/latest` 仍指 `v0.4.53`（12-13 发布）。而 main 的 `Cargo.toml`、`.release-please-manifest.json`、`CHANGELOG.md` 顶部都已经写着 0.4.54——仓库内一切看起来都是「已发版」，照文档（一律走 `releases/latest`）装的人两天多拿到的都是旧二进制。同期常驻的下一个发版 PR #411（release 0.4.55）的 CHANGELOG diff 有 **224 条**，而真实增量只有 4 条。

**根因：** 发版是两段，且中间段没有门禁。合并 release PR 只把版本元数据写进 main（release-please 建的是 `draft: true` 的 release），**tag 必须由人补打并推**才算发出去；上一轮做完第一段就收工。缺 tag 还有第二个后果：release-please 找不到上一次发布的锚点，重算下一个发版 PR 时把历史条目整段重列（`#150` / `#154` / `#156` 这类远古条目回来了，`帮助系统改为命令注册表驱动` 在 main 上已经出现过 2 次，还要加第 3 次）。

**修复：** 把 tag 打在发版提交上（用 `git log -1 --format=%H origin/main -- .release-please-manifest.json` 取，实测 `e8c20c3`，它只动了 5 个版本元数据文件），`git tag -a v0.4.54 e8c20c3` → `git push origin v0.4.54`。**人推的 tag 会自己点火 `on: push: tags: v*`，不需要再 `gh workflow run release.yml --ref`**——重复触发会让两个 run 抢同一个 release。

**防复发：** 判「这一版发完了没有」只看三条实测，不看 CHANGELOG：tag 存在、`draft=false`、资产数 11；缺一条就是没发完。这条判据已补进 [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md) 的终检步骤。另外看到发版 PR 的 CHANGELOG 增量有上百行时**别急着关也别手改**，先查上一个 tag 在不在——补上锚点后 release-please 会自行重算收敛。

**证据：** 2026-12-16 实测：tag 推送后 run `49600739332` 由 `push` 自动触发，8 个 job 全 `success`（20 分 32 秒）；终检 `draft=false` / 11 资产 / `publishedAt=2026-12-15T17:39:30Z`，`releases/latest` 切到 `v0.4.54`；#411 在推 tag 后 4 分钟（17:19 → 17:23）自行重算，CHANGELOG 增量从 224 降到 4 条（恰是 `e8c20c3..origin/main` 的 4 条 feat/fix）。发布资产 smoke：`shasum -a 256 -c` OK，`moonpub --version` → `moonpub 0.4.54`，隔离目录 `init` → `new` → `render` → `check --json` 得 `"publishable":true`。

**可迁移的部分：** 两段式流程里，第一段有记录（CHANGELOG、manifest 都改了）不代表第二段发生过；完成判据只能取最终产物（tag 存在 / `draft=false` / 资产数），不能取中间段的文档。缺掉的中间产物还会污染下一轮的输入（锚点丢失把 CHANGELOG 重列 224 条），所以「补完断点」比「修坏掉的下一轮产物」便宜得多。

## 2026-12-17 「不要只信 CI success」写了两年却只有人工 runbook：已发布资产无人机检

**现象：** `docs/RELEASE_CHECKLIST.md` 第 6 步从很久以前就写着「下载资产跑一次真实 smoke，不要只信 CI success」，但这句话背后没有任何机器执行者。更糟的是仓库里唯一真正跑过的 smoke（`release.yml` 的最后一步）验的是 `$RUNNER_TEMP/moonpub-release-archive-smoke` —— **本次构建刚打出来的那个包**，而用户 `curl | tar` 拿到的是发布后从 `releases/download` 取回的另一份文件。两个对象之间隔着一次上传：截断、漏传某个平台、插件包名里的 tag 写错、资产齐全但传上去的是旧二进制，全发生在构建成功之后，构建期 smoke 一个都看不见。v0.4.14 的「release 已发布 / 0 资产」就是这条路径，当时只能靠人工终检发现。顺手还挖出一条文档事实错误：runbook 原话是「Windows 那个可能只是大小写差异，转成小写再比」，2026-12-17 对真实 v0.4.56 资产实测，`shasum -a 256 -c moonpub-windows-amd64.zip.sha256` 根本不是大小写问题而是**直接失败**，报 `: No such file or directory64.zip` —— `Get-FileHash` 写的是大写 hex，而 `Out-File -Encoding ASCII` 写的是 CRLF，末尾那个 `\r` 被 `shasum` 算进了文件名（`od -c` 复核）。

**根因：** 「验证」被当成了构建阶段的一件事，而发布是构建之后的另一个阶段，没有独立的验收者。加上人工 runbook 的口径没有守卫，写错一个事实（大小写 vs CRLF）能安静活很久，下一次照抄的人只会以为是自己环境的问题。

**修复：** 新增 `src/bin/release-smoke.rs` —— 一个**只读目录、自己不下载任何东西**的对账器（下载交给 `gh release download`，职责分开，否则它既要有网络又要在 CI 里管凭据）。四件事分别可红：名单齐全性与「多出长得像发布件的文件」、每个 `.sha256` 重算比对、`--version` 输出与 tag 一致、退出码三码分家（`0` 全对上 / `1` 有不符 / `2` 输入错）。接线：`scripts/release-smoke.sh` 薄转发、`.github/workflows/release-asset-smoke.yml`（`on: release: [published]` + `workflow_dispatch`，下载资产 → 解包 linux-amd64 跑 `--version` 与 `init/new/render/check` → 对账）、`Justfile` 的 `release-smoke-selftest` 进 `fast` / `check`、`build.yml` 新增 `Release asset reconciler selftest` 让 shim 每 PR 都被跑、`gates.toml` 12 道、`invariants.toml` id=77、红线 196→197 条。runbook 那句改成实测事实并给出正确手工写法（`awk '{print tolower($1)}'`）。

**防复发：** ① **期望值不得与真值同源**：对账器内部的 `PLATFORMS` 名单由 `--list-assets` 打出来，交给 `tests/release_smoke_contract.rs::expected_asset_names_track_the_release_matrix` 与 `release.yml` 的 `suffix:` 行对账。没有这一层，合成自测矩阵与数组完全自洽 —— 把 `macos-amd64` 写成 `macos-intel`，13 个场景照样全绿（注入 M7 实测正是如此）。**（2026-12-17 同日补正：这条已过期）** 场景表改造后改 `PLATFORMS` 是两层同红 —— 每条红场景的 `expect` 片段写死了资产名，名单一改片段就匹配不上；「只有第三层抓得到」如今只剩真值侧漂移那一个方向 （注入 I9），见后一条「场景函数有权给自己的结论」。② **恒红的门禁等于没有门禁**：`.sha256` 必须同时认 unix 的小写 hex + LF 与 Windows 的大写 hex + CRLF（`sha256_lines_accept_the_two_written_shapes` 把 `\r` 与大写钉成断言，并配一条 `case_crlf_uppercase_checksum` 绿场景）；「多出资产」只按 `moonpub-` 前缀判定，下载目录里顺手放的 `version.txt` 不算资产 —— 这条是自己的测试逼出来的：`a_matching_release_exits_zero` 一度红在「多出 `version.txt`」，而真实 workflow 就会在资产目录里写 `version.txt`。③ 判据不留**永远走不到的分支**：`run()` 直接返回 `i32` 而不是 `Result`，输入错在 `parse_args` 就挡掉；留一个不可达的 `Err` 只会给变异测试多一个抓不住的存活体。④ 自测的临时目录名必须带进程内序号（`{name}-{pid}-{seq}`）：只带 pid 时 `cargo test` 把一个 binary 的多个测试丢进同进程多线程，同名场景算出同一个目录，Drop 会删掉别的线程正在用的目录，把矩阵跑成随机红 —— 坏在一个根本不存在的产品缺陷上，最难查。⑤ 用一次性 Rust harness 做注入回验（`target/relsmoke/inject-relsmoke.rs`），锚点必须**恰好命中一次**，否则锚点漂移会让「注入后仍绿」变成假绿。

**证据：** 真实数据 —— `gh release download v0.4.56` 的 11 个资产整体绿（`[release-smoke] OK：11 个资产齐全且 sha256 一致、--version 输出与 tag v0.4.56 一致`），`--list-assets` 与 `gh release view v0.4.56 --json assets` 逐行 `diff` 干净；五类坏形态逐条精准变红：假 tag（2 条：缺 `…-v0.4.55.zip` + 多出 `…-v0.4.56.zip`）、篡改（1 条，同时打记录的 `53551d67…` 与实际 `f0634c4c…`）、删插件包（1 条）、空目录（11 条「缺资产」，即 v0.4.14 的形状）、版本不符（1 条，带实际输出 `moonpub 0.4.55`）；三类输入错一律 rc=2（无参 / 缺 `--assets-dir` / 未知参数）。守卫 —— `--selftest` 13 场景（8 红 / 5 绿）全 OK，bin 内 7 条单测 + `tests/release_smoke_contract.rs` 7 条进程契约测试。可证伪性 —— 9 条注入 `INJECT OK`、`restored_identical=true`、干净树两层皆绿；其中 **M7（平台名写错）与 M9（`--list-assets` 入口失效）都是 A 层 `--selftest` 仍 rc=0、只有 B 层契约测试红（**2026-12-17 同日补正**：M7 那半边已随场景表改造变成两层同红，`--list-assets` 那半边本轮未在新 harness 里重放；现在唯一仍成立的「只有第三层」是注入 I9 的真值侧漂移。可证伪性现由 10 条注入承载，见后一条的证据段）**，那正是 B 层存在的全部理由。同一个 v0.4.56 发布二进制在本地隔离目录跑完 `--version` → `--help` → `init` → `new` → `render` → `check` 均 rc=0，证明 workflow 里那步的形状不是凭空写的。门禁数字绑当时 push 的树 `343380f`（基线 `98a9f28` = 当时的 `origin/main`；分支此后 rebase 过两次，最终树另计）：`nextest` 2613 passed / 2 skipped、`check-clean` 2327 个生产函数 / 33 笔在册债、`check-invariants` 77 条（auto 76 / manual 1）+ `--selftest` 11 场景、`check-gates` 12 道 + `--selftest` 16 场景、`check-actions` 53 处 `uses:` 全登记、`lint-docs --changed` 0 issues、`typos` 干净。

**边界：** ① **新 workflow 一次都没在 GitHub 上跑过**（2026-12-17 同日补正：真正的原因不是「没发版」，而是这个文件本身被 GitHub 判无效，见下一条） —— `release-asset-smoke.yml` 靠 `on: release: [published]` 点火，本轮没有发版，所以「已发布资产机检已在 CI 生效」这句话现在不成立，成立的是「每 PR 都会跑 `--selftest`」和「本地对真实历史资产已取证」；首条证据要等下一次真实发版的 run 记录。（2026-12-17 二次补正，**取代上面整句 ①**：文件修好当天已在 GitHub 真跑四条 —— 两条绿 `50091294694`（v0.4.58，latest fallback）/ `50093023764`（v0.4.44，显式非 latest tag），两条刻意负向对照 `50093719244`（一次性空草稿）/ `50095651193`（现成的 v0.4.8），取证见本节最后一条；上面那整段保留为当时的实测，不当现状。仍成立的只有「手动 dispatch 一次就机检一次」，「每次发版自动对账」不成立 —— `on: release: [published]` 受 `GITHUB_TOKEN` 事件规则限制至今不点火。）② 它只证明发布出来的资产与**名单 / 校验和 / 版本号**三件事自洽，不证明 `release.yml` 的构建本身正确 —— 构建产物内容错但上传完整时，sha256 与 `.sha256` 照样一致。③ 只对 runner 平台（linux-amd64）真的执行过 `--version`，其它平台的资产只验校验和，不验能否运行；本机平台的真实运行仍靠下面「发布后回归」那两步人工做。④ 13 个自测场景证明的是对账器的判据会红，不是证明 `gh release download` 在 CI 里成功；workflow 里那步特意 `|| echo "::warning::"`，把「下不到」交给对账器逐条报缺，而不是让 `gh` 提前中断 —— 所以它的失败信息永远是「缺哪几个资产」而不是一个 curl 错误。

## 2026-12-17 本地门禁全绿而新 workflow 静默不跑：`run:` 注释里一个空插值判废整个文件

**现象：** PR #475 推上去之后 `gh run list --branch feat/release-asset-smoke` 只有一条 run：`49871401494`，`event=push`、`name` 显示的是**文件路径**而不是文件里的 `name: release-asset-smoke`、耗时 `0s`、结论 `failure`、`gh run view --json jobs` 返回**空数组**；`gh run view 49871401494` 的提示是 `This run likely failed because of a workflow file issue.`。同时 `gh pr checks 475` 报 `no checks reported`，`gh api repos/…/commits/<sha>/check-runs` 返回空列表 —— 连本该由 `pull_request` 点火的 `build.yml` 也没有 run。而本地那一整套（`fmt` / 严格 `clippy` / 2613 条 `nextest` / coverage / invariants / gates / lint-docs）全绿。日志拿不到（`attempts/1/logs`、`check-runs`、`annotations` 三个端点都空或 404），所以现场只剩「有个 0 job 的红 run」这一个信号。

**根因：** 新 workflow 的 `run: |` 块里有一行 shell 注释，为了说明「不要插值事件数据」把空的插值花括号原样写了进去。Actions 在把脚本交给 shell 之前会先对**整个字符串值**做表达式求值，`#` 在 block scalar 内部只是脚本正文，不是被 YAML 剥掉的注释 —— 于是那个空表达式被送去解析，报「unexpected end of input」，GitHub 判定**整个文件**无效。它不产生任何 job、也不产生任何 check-run，所以在 CI 侧的表现不是「某步失败」而是「什么都没发生」：一条按文件路径命名的红 run + PR 上没有 checks。写这条注释时我以为注释是安全的，这个直觉来自 YAML（注释不参与解析），但插值发生在 YAML 之后、shell 之前。

**修复：** ① 把那行注释改成中文描述（不再出现那对空花括号），并在原位留一句「这里刻意不写那对花括号：注释也是 run 脚本的正文」。② 把这条判据变成门禁，加在 `src/bin/check-actions.rs`（`just check` 的 `ci-actions` 里已有它，不必新增 job）：`expression_problems()` 逐行扫 workflow，**block scalar 内不剥 `#`、YAML 层剥到第一个 `#`**，空插值与未闭合插值分别上报，退码仍是 `0` 全对上 / `1` 有坏形状 / `2` 输入错；`check()` 现在一条命令同时跑 `uses:` 清单与插值两判，两条规则共用同一套文件发现逻辑（`workflow_files()`），避免「一边扫得到一边扫不到」。自测矩阵由 4 场景涨到 9 场景（新增 2 红 + 3 绿），bin 内单测由 6 条涨到 14 条。

**防复发：** ① **绿不等于跑过，而「没有 checks」也不等于「CI 坏了」**：一条 0 个 job 的 run 与一条成功的 run 都能让「CI 没有红叉」成立，所以判据是 `gh pr checks` 有没有出现那五个 job，不是有没有红叉。但 `no checks reported` 至少有两条完全静默的成因，按核对成本从低到高排：先 `gh pr view <n> --json mergeable,mergeStateStatus`（`CONFLICTING` 就够了），再看 workflow 文件是否被判无效。本轮把它写进了 `docs/RELEASE_CHECKLIST.md` 的发布后回归首行。② **判据的边界必须自己可证伪**：YAML 注释不会被求值，所以往 `build.yml` 顶部注释里塞同样的空插值，两层都必须仍判绿（注入 W2 实测 rc=0）—— 少了这条绿半边，判据会被放宽到「看见 `#` 就剥」，那样真实缺陷反而扫不到（注入 C4「认不出块标量」正是这个形状，B 层红）。③ **判据退化要有人发现**：恒空 / 恒红 / 不剥注释 / 认不出块标量 / 不报未闭合，五条注入全部红在合成矩阵或单测上；恒空那条还会被 `the_real_repository_scans_many_expressions_and_reports_nothing` 的 `checked >= 20` 抓住 —— 数到的插值条数本身就是「扫描器还活着」的证据，只看「没问题条数 = 0」会把空壳读成通过。④ **两个判据共用同一次文件发现**：`both_rules_report_the_same_workflow_file` 喂一个既有旧版 action 又有坏插值的文件，断言两条规则报的是同一个路径。⑤ **自测的场景表自己也会退化**：那一轮写下的绿场景里，有一条的 body 是用 <code>format!("… $&#123;&#123; &#125;&#125; …")</code> 拼的，而 <code>&#123;&#123;</code> / `}}` 在 `format!` 里是转义，渲染出来是 `${ }` —— 场景照样绿，因为它已经不含任何插值。改成 `const` 字面量并新增 `the_scenario_matrix_carries_every_group`（两组条数 4 / 5、退码分布、每条插值场景的 body 真的含 <code>$&#123;&#123;</code>、描述不许重复），把「场景表还在测东西」变成断言而不是人眼约定。

**证据：** `actionlint`（本机 go/bin，不在 CI 里）独立指出同一处：`release-asset-smoke.yml:62:638: unexpected end of input while parsing variable access … expecting "IDENT" [expression]`——注意那个列号是从 block scalar 起算的字符偏移，不等于源文件行号，所以不能拿它直接指行。因果由一个三行对照钉住（一次性脚本 `target/relsmoke/isolate.rs`，把 HEAD 版那个坏文件写进临时目录，同一份内容同时交给 `actionlint` 与 `check-actions`）：原文 → 两边都 rc=1，且本项目判据点名 `.github/workflows/release-asset-smoke.yml:75 插值表达式是空的`；只把那一个 token 换成中文描述 → 两边都 rc=0；把同样的空插值移到 YAML 层注释（`permissions:` 之前）→ 两边都 rc=0。第三行既是因果证明，也是「YAML 注释不会被求值」这条边界的第三方印证 —— 两个互不相关的实现给出同一张 1/0/0 表。修完后 `actionlint` 对整仓库 rc=0。7 条注入 `INJECT OK`、`注入条数=7 已执行=7 未按预期=0`、干净树 A rc=0 / B rc=0：`W1 退回真实缺陷 → A rc=1`（输出含文件名、行号与「插值表达式是空的」）且 B rc=101；`W2 YAML 注释里的同样写法 → A rc=0 / B rc=0`；`C1..C5 → B 全部 rc=101`。最终树（`1e13bad` + 两笔）门禁实测：`nextest` 2641 passed / 2 skipped、`check-clean` 2378 个生产函数 / 31 笔在册债、`check-invariants` 78 条、`check-gates` 12 道、覆盖率 TOTAL lines 81.54%（`bin/check-actions.rs` 94.02%）。真实仓库现状：`[check-actions] OK：53 处 uses: 全部登记且为 Node 24/composite，38 处插值表达式全部可解析`、`selftest OK：9 个场景全过`、`cargo test --bin check-actions` 14 passed。`invariants.toml` id=78（8 条 `also`）、`gates.toml` 的 `ci-actions` why 改写成 9 场景口径（表仍是 12 道）、红线新增 1 条（三棵树逐版实测 196 → 197 → 198 条、154741 → 156126 → 157957 字节，`AGENTS.md` 计数同步，由 `agents_boundary_index_matches_the_boundaries_file` 对账；初稿写的「198 条不变、只扩写」与 `git diff` 不符，已按实测纠正）。

**边界：** ① 这是**行级近似**，不是完整 YAML 解析：单引号标量里含 `#` 会被当成注释起点而截断（只漏报、不误报），跨行的插值不判。② 本地判据绿推不出 GitHub 一定接受该文件 —— YAML 语义本身、runner 镜像、`permissions`/secrets 都在它之外；本轮的最终确认只能是 push 之后 PR 上真出现那五个 job。③ `actionlint` 没进 CI（要新增工具与安装步骤），本轮只在 `check-actions` 里补了会致命的那一类；它还能查出 shell 级问题，那些仍靠人工。④ **初稿那句「一个坏 workflow 连带挡掉了同仓库其它 workflow」是错的归因，落地当天复看即推翻**。三条早期 head（`343380f` / `57a818e` / `bd20521`）用 `git merge-tree --write-tree` 复算，全都与当时的 `origin/main` 冲突（`PROGRESS.md` 至少一处，`57a818e` 对 `1e13bad` 还多撞两份文档），只有修完并 rebase 后的 `fa9c5a7` 返回 `rc=0` —— 而它也正是唯一出现五个 job 的那次。机制有官方依据：GitHub 官方文档写明 “Workflows will not run on `pull_request` activity if the pull request has a merge conflict”（<https://docs.github.com/actions/using-workflows/events-that-trigger-workflows>） —— 因为 `pull_request` 的 run 跑在 GitHub 临时造的 merge ref 上，有冲突就建不出那个 ref。所以 `build.yml` 的静默由「PR 有冲突」单独解释，不需要「兄弟 workflow 连坐」这个假设。可分的对照其实当时就在手上：`57a818e` 那次 workflow 已经修好、仍然零 run。**同一时间动了两件事就必须拆开归因**，否则会把相关写成因果，而这条错误结论本来会被下一个人当成 GitHub 的行为规范。

## 2026-12-17 门禁二进制的 `--selftest` 是恒绿的：scoped 变异扫出 21 条存活，15 条在「量尺的那几层」

**现象：** `src/bin/check-actions.rs` 是 `just check` 与 CI 里都挂着的门禁，上一笔落地时自己写下「本轮未跑 scoped 变异测试，可证伪性由 9 场景 + 14 单测 + 7 注入承载」。补跑 `./scripts/mutants.sh --module bin/check-actions --jobs 2 --timeout-multiplier 10`（cargo-mutants 27.1.0）：**108 个变异体 = 81 caught / 21 missed / 1 timeout / 5 unviable**，48 分钟。存活里最刺眼的一条是 `454:5: replace main with ()` —— 把整个 `main` 换成空操作、进程永远退 0，仓库里**没有任何测试会红**；同理 `403:5: replace selftest -> i32 with 0`（自测永远打印全过）。也就是说：这道门禁的「有自测」和「自测有效」在输出上长得一模一样。

**根因：** 不是判据写错了，是**验证判据的那几层自己没有验证者**，且分两类成因。① `selftest()` 是个 100 行的过程：场景比对、失败计数、退码换算全写在函数体里，没有任何调用者把它们当「输出可能出错」的函数看，所以把 `got == s.want && action_ok && expr_ok` 的两个 `&&` 放宽成 `||`、把 `failed += 1` 换成 `-=`、把 `failed == 0` 换成 `failed != 0`，矩阵照样打印 `OK`。② `main` 的 flag 路由（`--selftest` / `--root` 的识别、`args.get(idx + 1)`）只有真起进程才量得到，而当时所有测试要么是 bin 内的纯函数单测、要么是打 `MockWechat` 的库测试，没有一条 spawn 过这个二进制。这与 2026-12-16 的 `check-gates` 完全同形 —— 同一个教训在第二个门禁二进制上再长了一遍，差别只是这次是变异测试先开口，而不是线上事故。

**修复：** ① 把 selftest 内部的三处判据抽成**可喂错答案的纯函数**：`scenario_passes(&Scenario, got, found, problems) -> bool`（一条场景到底算不算过）、`run_matrix(&[Scenario]) -> (usize, Vec<String>)`（场景表成为入参，测试才能递进一条被改坏的期望）、`selftest_code(failed) -> i32`（失败条数到退码的换算），各配反向单测；报告段落同样从 `check()` 抽成 `failure_report(&[Found], &[Problem]) -> Vec<String>`，因为 `delete !` 那两条（`243:8` / `255:8`）证明「退码仍然正确、但一个字都不告诉用户是哪个文件哪一行」是可以同时成立的。② 新建 `tests/actions_selftest_contract.rs`（9 条）走真进程，断言退出码 + 输出文本，形状与 CI 里那句 `./scripts/check-actions.sh` 一致。③ 补判据本体漏掉的 5 条断言，并加第 10 个场景「与块键同缩进的 YAML 注释」——`indent > key` 改成 `>=` 只影响同级行，而原矩阵里**没有任何同级行形状**，两个判据在真实输入上完全同输入，所以那条变异体无处可死。④ 删掉 `scenario_passes` 里「退码 2 时免掉 action 点名」的豁免。⑤ 2 条按坐标登记进 `.cargo/mutants.toml` 并配前提测试。第二轮：**118 个 = 113 caught / 0 missed / 0 timeout / 5 unviable**，同样 48 分钟。

**防复发：** ① **判据里不留永不触发的宽容面**。那个 `got == 2 ||` 豁免接住的是首轮 `422:17: replace == with !=`：取反后 `action_ok` 对所有非退码 2 的场景恒真，而矩阵里唯一 `want: 2` 的场景本来就是 `action: None`（`is_none_or` 直接短路，闭包根本不求值）——它在真实输入上从不生效，只提供「把 `==` 改错也没人发现」的能力。写「暂时宽一点」的分支时必须同时问：**今天有哪条输入需要它？** 答不出就删，将来真要加，让它红一次再说。② **恒绿的自测与有效的自测在 stdout 上无法区分**，所以自测的内部判据必须是纯函数、必须被递进错答案；只在真实矩阵上跑 `selftest` 是证明不了它的（本轮实测 8 条存活全在那函数体内）。③ **门禁二进制要有一层真进程契约测试**：CI 与用户拿到的是退出码，不是 `check()` 的返回值，纯函数测试永远测不到 flag 路由。④ **排除要区分「等价变异」与「变异后永不返回」，且各配一条前提测试**。`195:39` 的 `+2 → -2` 是等价变异（回退落点那 2 字节正是 `}}`）；`195:31` 的 `inner_from + width → inner_from - width` **不是**等价变异，是永不返回（深缩进 + 短正文时游标退回同一个 <code>$&#123;&#123;</code>，日志 `TIMEOUT … in 1s build + 304s test`）。两者都写进 `exclude_re`，但 `excluded_cursor_advances_keep_their_premises` 把两条前提钉成断言 —— 排除在写的那天是对的，代码一动就从「合理」变成静默漏洞，这条测试的作用是让它在失去依据当天变红。曾考虑改成 `saturating_*` 或加 `debug_assert!`，都没做：那会与同一行的 `> → >=` 造出 `next == from` 的新死循环，把一个可断言的错值换成另一个不可断言的形状。⑤ **`--jobs` 的拐点在 `src/bin/*` 上更严**：每条变异都要跑整包 2677 个测试，`--jobs 2 --timeout-multiplier 10` 两轮都是 48 分钟、0 假超时；`--jobs 4` 已在隔壁 `check-gates` 那轮造出 4 条假 Timeout（降 jobs 后全部转 Caught），所以本轮一上来就没试 4。⑥ **`mutants.sh` 的 `--list` 是排除生效性的唯一便宜判据**：登记完必须复跑，确认 `195:*` 的两条 `with -` 消失、两条 `with *` 还在（首轮实测 caught，不许顺手排掉）。另外又踩了一次上轮刚记下的工具陷阱：编辑工具写 `.cargo/mutants.toml` 会把全文数组从 2 空格重排成 4 空格（实测 410 insertions / 377 deletions），`taplo check` 一字不说，判据是 `taplo fmt --option reorder_keys=true --check`；修法是 `git checkout` 后按 2 空格重贴，再用 `git diff --numstat` 收成 `34 0`。

**证据：** 首轮 `target/mut-ca.log` 第 18 行 `TIMEOUT  src/bin/check-actions.rs:195:31: replace + with - in expression_problems in 1s build + 304s test`，`missed.txt` 21 行逐条按函数归类（判据本体 5 + 报告段落 2 + `selftest` 内 8 + `main` 5 + 等价 1），基线 `58s build + 27s test`、auto timeout `304s`。第二轮 `target/mut-ca2.log`：`118 mutants tested in 48m: 113 caught, 5 unviable`，脚本尾行「抓住 113 / 存活 0 / 超时 0 / 无法变异 5 / 全部被抓住」，归档 `target/mutants.out.ca2/`。守卫现状：`./target/debug/check-actions --selftest` 打印 `selftest OK：10 个场景全过`；`cargo nextest run --all-features --bin check-actions --test actions_selftest_contract` **30 passed**（bin 内 21 + 契约 9）。`./scripts/mutants.sh --module bin/check-actions --list` 在 rebase 前后都是 **118** 条。`./scripts/mutants.sh --audit-exclusions`：`46 条（基线 11520 个变异体）——命中 45 / 死条目 0 / 在途 1 / 过期声明 0`。数字绑最终被测树（`463df63` + 本笔）：严格 clippy 0 warning、`nextest` **2677 passed / 2 skipped**、`check-clean` **2411 个生产函数 / 31 笔在册债**（无需 `--bless`）、`check-invariants` 78 条（auto 77 / manual 1）、`check-gates` 12 道、`./scripts/coverage.sh` TOTAL lines **81.71%**（`bin/check-actions.rs` 单文件 lines **98.79%**，上一稿 94.02%）、`lint-docs --changed` 0 issues、`typos` rc=0。登记：`invariants.toml` id=78 的 `also` 8 → 15 条、`gates.toml` 的 `ci-actions` why 改写成 10 场景口径（表仍 12 道）、`docs/TEST_COVERAGE_ZH.md` 的 workflow 机检段补两层可证伪性与绑树说明。**落地与远端取证**：PR #484 squash 到 main 为 `37b2983`（PR 头 `0e772fb`，run `49967471734`），落地后 `git diff --stat 0e772fb origin/main` 为空；五个 job 全 SUCCESS，且本地那套数字在远端逐条复现——`test` job 自己的日志给出 `2677 tests run: 2677 passed, 2 skipped`、9 条契约测试在该次 run 的第 2459 / 2461–2468 个位置均 PASS、`moonpub::bin/check-actions tests::` 去重 21 条、「不变量守卫对齐：78 条（auto 77 / manual 1）」、「[check-actions] selftest OK：10 个场景全过」；`coverage` job 的报表行 `bin/check-actions.rs … 98.79%` 与 `TOTAL … 81.71%`。**这一轮还纠正了自己写下的两处数字**：`also` 实为 8 → 15（误作 9 → 16），`.cargo/mutants.toml` 的最小 diff 实为 34 insertions / 0 deletions（误作 `33 0`）——判据是对着落地的 git 对象重数，而不是对着记忆；写「本轮改了 N 条」的记录在落地后应当回查一次，否则错数字会带守卫名一起进 main，看起来比真相更可信。

**边界：** ① **本轮只闭合了 `check-actions`**：`release-smoke` 那一半（138 个变异体）在同一天的下一轮补跑，结论与两处旧口径的纠正见下一条 —— 本条那句「对 `release-smoke` 不成立」在写下时是真的，别拿它当现状读。② 第二轮跑在追加前提测试**之前**，只能靠「cargo-mutants 不测 `#[cfg(test)]`」+「改前后 `--list` 都是 118 条」论证结论可迁移，它不是同一棵树上的一次连续 run。③ 变异测试全绿只说明「这些行改错了有测试会红」，**证明不了判据本身与 GitHub 的表达式语义一致** —— 那仍然是 push 后 `gh pr checks` 真出现那五个 job，见上一条的 边界 ②。④ `--audit-exclusions` 依旧只在人主动起 `./scripts/mutants.sh` 时才跑，不在 `just check`、不在 CI（CI 没装 cargo-mutants，成本要先定），所以「排除表在 main 上坏掉」目前仍靠下一次跑的人发现。**④ 已被 2026-12-18 那轮取代**（上面整句④保留为当时的实测，不当现状）：`build.yml` 的 test job 现在多了一步 `./scripts/mutants.sh --install --audit-exclusions`，每个 PR 与每次 push main 都跑，「那一步还在不在」由 `tests/gates_selftest_contract.rs::the_exclusion_audit_is_wired_into_ci` 对账（`invariants.toml` id=80）。「CI 没装 cargo-mutants，成本要先定」两个子句全部作废：工具由脚本自己的 `--install` 分支装（版本单点钉在 `PINNED_MUTANTS`），成本实测是「条目数 + 1」轮 `--list`（本机 46 条→ 47 轮，单轮 1.06–1.99 秒，原始逐轮值见 2026-12-18 那条），不编译不跑测试。而「成本要先定」里真正怕的那件事——Linux runner 上基线清单不同会不会误报死条目——答案是它不成立，因为 `cargo mutants --list` 根本不评估 `#[cfg]`（实测：`#[cfg(windows)]` 的函数在 darwin 上照样列出变异体）。详见 `writing/operations/` 的 2026-12-18 那条。

## 2026-12-17 场景函数有权给自己的结论：`release-smoke` 首轮 138 个变异体活下来 30 条，20 条是同一个形状

**现象：** `src/bin/release-smoke.rs` 是 #475 落地的已发布资产对账器，落地时自述「三层可证伪 + 9 条注入」。补跑 `./scripts/mutants.sh --module bin/release-smoke --jobs 2 --timeout-multiplier 10`（cargo-mutants 27.1.0，基线 `48s build + 25s test`，auto timeout 251s）：**138 = 101 caught / 30 missed / 2 timeout / 5 unviable**（脚本自报 `138 mutants tested in 2h`）。30 条存活里 **20 条是同一个形状**：`replace case_* -> Result<Vec<String>, String> with Ok(vec![])` 或 `Ok(vec!["xyzzy".into()])`，覆盖 `case_full_dir` / `case_missing_one` / `case_tampered_asset` / `case_checksum_names_a_ghost` / `case_malformed_checksum` / `case_empty_checksum` / `case_crlf_uppercase_checksum` / `case_unexpected_extra` / `case_stray_file_is_not_an_asset` / `case_plugin_zip_named_wrong` / `case_version_mismatch` / `case_version_noise` / `case_version_bare_tag` 十三条场景；另有 `selftest` 函数体内 5 条（`failed += 1` 改 `*=` / `-=` 各两处、`failed > 0` 改 `<`）、`run_case -> Result<bool, String> with Ok(true)` 1 条、`usage -> &'static str with ""` / `"xyzzy"` 2 条、`case_scrape_name -> String` 2 条。最刺眼的是组合效果：把 `run_case` 换成恒 `Ok(true)`、每条 `case_*` 换成常量返回，`--selftest` 会逐条打印 OK 并退 0，而它对资产目录的真实判定能力已经是 0 —— 上一笔写下的「有自测」在这一刻与「自测有效」在 stdout 上完全无法区分。

**根因：** 场景函数**既造现场又算自己的结论**。旧形状 `case_tampered_asset(dir) -> Result<Vec<String>, String>` 返回一份原因列表，`run_case` 只判「列表空不空」，列表内容究竟是从 `collect_problems` 推出来的、还是函数自己编的，没有任何一层量得到；把函数体换成常量返回时，「红场景仍然有原因、绿场景仍然没原因」这个断言就自动成立了。这与 2026-12-17 的 `check-actions`、更早的 `check-gates` 同形 —— 同一个教训第三次长在门禁二进制上，差别只是这次是变异测试先开口，而不是线上事故。第二条成因是测试形状本身：`usage` 与 `case_scrape_name` 一条内容断言都没有（前者只在真起进程比 stdout 全等时经过，后者拼临时目录名，返回常量不影响任何结论），所以工具能生成的 `with ""` / `with "xyzzy"` 两代变异体全都无处可死。

**修复：** ① **判定权上移到 harness**：`setup: fn(&Path) -> Result<(), String>` 只造现场，期望片段写进数据字段 `expect: &'static [&'static str]`，判定由 harness 走被测代码的真实入口 `collect_problems`，场景函数再也无法给自己打分。② 把判定抽成**可喂错答案的纯函数**并各配反向单测：`case_matches`（`case_matches_rejects_each_way_of_being_wrong` 递进五种「不算过」的形状：条数不等 / 片段不匹配 / 空对非空 / 多一条 / 少一条）、`run_matrix`（`run_matrix_notices_a_flipped_expectation`，场景表成为入参，测试能递进一条被改坏的期望）、`selftest_code`（`selftest_code_maps_any_failure_to_one`），再加 `a_gutted_setup_is_reported_as_wrong` 直接证明「把 setup 换成空操作」会让两侧同时变红。③ `usage_names_every_flag_and_the_exit_codes` 逐个 flag 加三个退出码都断言在文本里，`case_scrape_name_keeps_only_ascii_alnum` 直测；`--help` 另有一条进程测试（`help_flag_prints_the_usage_and_exits_zero`）。④ 补 `a_failing_setup_is_counted_and_named`：真矩阵里所有 setup 都成功，`Err` 分支的计数器一次都不走（第二轮唯一存活 `638:24` 的 `failed += 1` 就是这个），只有喂一条 `setup: |_| Err(...)` 的场景才量得到。⑤ 契约层 `run()` 从裸 `Command::output()` 换成 `try_wait` 轮询 + `WAIT_LIMIT = 10s` + 到点 `kill` 并 `panic!`。第二轮（改造后的形状，`--jobs 2 --timeout-multiplier 20`，auto timeout 509s）：**123 = 116 caught / 2 missed / 0 timeout / 5 unviable**，47 分钟；那 2 条即 ④ 的对象，按同一算子手工注入（I1 `*=` / I2 `-=`）复验为红。

**防复发：** ① **门禁二进制的合成场景表里，场景不许给自己打分**：`setup` 的签名里不能有 `Vec<String>` 这种「结论」出口，判定必须在 harness。写下一条自测场景时先问：**把这个函数体换成常量返回，会有什么测试红？** 答不出就是这条场景没在测东西 —— 首轮那 20 条存活证明「肉眼看着像断言」的函数体在变异测试面前是透明的。② **Timeout 的判读只能看每条自己的 `log_path`**：首轮那 2 条 Timeout 逐条开日志是两种东西。`269:15: replace += with -= in parse_args` 是真死循环，但它**本该记 Caught**：`selftest_flag_reaches_the_matrix_and_reports_ok` 在 0.022s 就红了（usize 下溢 panic → 退 101），另外 6 条挂在没有超时的 `output()` 上各 215 秒，把整轮推到 251s auto timeout（`127/2677 tests were not run due to signal`），到手的红被记成 Timeout。另一条 `463:5: replace case_unexpected_extra -> ... with Ok(vec!["xyzzy".into()])` 是**假超时**：日志里没有任何 FAIL、`release-smoke` 的测试全 PASS，是无关的慢测试（`package_all::run_package_all_*` 138.8s、`xhs_package::transcode_*` 93–96s）撞上限被砍 —— 诚实的读法是「它其实是一条存活」，所以首轮真实存活数应读作 31。同一个 `行:列` 下有 `_001` / `_002` 三份日志，按坐标拼文件名一定读错。③ **真起进程的契约测试必须自带子进程超时**：「永不返回」是可以断言的错，前提是这个测试自己会先结束并把现场清掉；否则一次挂死换来的不是结论而是 Timeout。④ **cargo-mutants 27.1.0 没有 `--function` / `-F` 选择器**（只有 `--shard` / `--sharding` / `--file`），想只复验个别坐标只能手工注入，别把「定向重跑」当成可用能力来规划成本。⑤ **补测试不改变异体清单，但要当场证明**：cargo-mutants 不注 `#[cfg(test)]`，本轮改前后 `./scripts/mutants.sh --module bin/release-smoke --list` 都是 123 条、`634:24` 与 `638:24` 四条都还在，所以「第二轮的结论对补测后的树仍成立」不是推测。⑥ 工具生不出变异体的四类位置仍要逐条手工注入（删语句、删整条方法链、改数组元素、改常量字面量），并且注入必须反向校「字节确实变了」——本轮 I4 第一版写成不编译（E0308），harness 把它报成 BROKEN 而不是 WRONG，这个区分正是价值所在。

**证据：** 首轮归档 `target/mutants.out.rs/`（`missed.txt` 30 行、`timeout.txt` 2 行、`log/` 逐条日志），`outcomes.json` 的 `total_mutants=138` / `caught=101` / `missed=30` / `timeout=2` / `unviable=5`，脚本尾行「抓住 101 / 存活 30 / 超时 2 / 无法变异 5」。第二轮归档 `target/mutants.out.rs2/`：`123 mutants tested in 47m: 2 missed, 116 caught, 5 unviable`，`missed.txt` 只有 `638:24` 的两条同算子。Timeout 的两条逐条读日志（`log/src__bin__release-smoke.rs_line_269_col_15.log` 第 7685 / 7735–7780 行：`FAIL [0.022s] selftest_flag…`、6 条 `SIGTERM [215.4–215.9s]`、`thread 'main' panicked at src/bin/release-smoke.rs:269:9: attempt to subtract with overflow`；`…_line_463_col_5_002.log` 第 8119 行 `Summary [248.122s] 2677 tests run: 2676 passed (15 slow, 1 leaky), 1 failed, 2 skipped`，唯一的 failed 是被 SIGTERM 的 `transcode_bytes_match_the_pre_refactor_build`）。子进程超时的效果单独复放了一次：同一处注入（`269` 的 `index += 1` → `-= 1`）下 `cargo nextest run --all-features -E 'binary(release_smoke_contract)' --no-fail-fast` 报 `Summary [10.356s] 8 tests run: 0 passed, 8 failed`（`target/relsmoke/i10-hang.log`）—— 从首轮挂 215s 记 Timeout，变成 10s 内 8/8 变红记 Caught。可证伪性现由 **10 条注入**承载（`target/relsmoke/inject-rs3.rs`，跑完按字节还原并复核一致，`注入验证：10 条全部按预期变红`）：I1 / I2 复放第二轮存活，I3 / I4 删 `setup` 里的语句，I5 删 `version.is_file().then_some(…)` 整条链，I6 / I7 改 `PLATFORMS` 元素与 `PLUGIN_PREFIX`（**实测两层同红**，旧口径「只有第三层抓得到」已按实测改掉并在 harness 注释里写明原因），I8 改 `strip_prefix('v')`，I9 注真值侧（`.github/workflows/release.yml` 删掉 `suffix: linux-arm64` 一行 → 契约层红、合成矩阵绿），I10 重放首轮那条真 Timeout。守卫现状：`cargo nextest run --all-features -E 'binary(release-smoke) + binary(release_smoke_contract)'` **22 passed**（bin 内 14 + 契约 8）。登记：`invariants.toml` id=77 的 `also` 8 → 16 条、`gates.toml` 的 `release-smoke-selftest` why 改写成 13 场景 + setup 只造现场 + 契约层自带超时口径（表仍 12 道）、`docs/TEST_COVERAGE_ZH.md` 的资产对账段更新分层口径与两轮变异证据、`docs/ARCHITECTURE_BOUNDARIES_ZH.md` 第 178 条纠正两处过期口径并新增 2 条红线（该节 17 → 19 条、全文 198 → 200 条、`wc -c` 160294，`AGENTS.md` 索引三处同步，由 `agents_boundary_index_matches_the_boundaries_file` 对账）。本轮还改掉了旧 ops 记录里那句「只改 `PLATFORMS` 里的平台名，合成矩阵抓不到」（`writing/operations/2026-12-17-已发布release资产第一次有机检.md`），见下一轮的补正段。

**边界：** ① 两轮跑在**改造前后两个不同形状**上：首轮测的是 `case_* -> Result<Vec<String>, String>`（旧），第二轮测的是 `setup` 只造现场（新）。它们不是同一次连续 run，「30 → 2」是形状变化的结果，不是「补了几条测试就降了 28 条」；真正属于补测试的降幅只有第二轮那 2 条。② 结论与树绑死：`--list` 恒等（123 条）只证明「补 `#[cfg(test)]` 里的测试」不改变集合，**改生产代码就会变**，所以引用这组数字必须连被测文件形状一起引用。③ 变异测试全绿只说明「这些行改错了有测试会红」，**证明不了对账器与真实微信/GitHub 资产一致** —— 那仍然是 `release-asset-smoke` 在真 tag 上跑出来的绿（v0.4.56 的 11 个资产）。④ 第二轮的 `0 timeout` 有两个成因：契约层自带超时，与 `--timeout-multiplier` 从 10 抬到 20（auto timeout 251s → 509s）。前者是本轮的改动，后者只是放宽了阈值 —— 无关慢测试（`package_all` / `xhs_package` 那几条 90–140s）仍在同一批里，别把 0 timeout 全记在自己的改动上。⑤ 注入 harness 在 `target/relsmoke/`（gitignore 内），是一次性产物；它证明的是「这些注入点各自会让指定的层变红」，要重放必须整份跑一次，别只引用其中一条结论。

## 2026-12-17 docs 里的裸 Liquid 定界符让 GitHub Pages 连挂 10 次：Jekyll 先跑 Liquid，CI 却只盯 Rust 与 Markdown lint

**现象：** `main` 上 `pages build and deployment` 从 `ed6fe3d`（#475，2026-12-16T19:18:36Z）起**连续 10 次 failure**，最新一笔落在 `48fc699`（run `49970681441`），而同一批提交的 PR 必过检查（test / coverage / msrv / secret-scan / windows-smoke）全绿。失败日志：<code>Liquid Exception: Liquid syntax error (line 3771): Variable '&#123;&#123;' was not properly terminated with regexp: /\}\}/ in ENGINEERING_LESSONS_ZH.md</code>，紧邻一条 <code>Liquid Warning: Liquid syntax error (line 179): [:end_of_string] is not a valid expression in "&#123;&#123; &#125;&#125;" in ARCHITECTURE_BOUNDARIES_ZH.md</code>。`grep -rn -E '\&#123;\&#123;|\&#123;%' docs --include='*.md' --include='*.html'` 显示：除 `_config.yml` 已 exclude 的 `superpowers/`（18 处），`docs/` 下 3 个文件 6 行共 8 处 <code>&#123;&#123;</code>，全部是把 GitHub Actions 插值写进中文叙述或代码片段；`&#123;%` 零命中。

**根因：** 仓库 Pages 源是 `/docs`，默认构建 Action 用 Jekyll 3.10.0（github-pages v232 / Liquid 4.0.4），**Markdown 转 HTML 之前先整篇交给 Liquid**。Jekyll 的 `Jekyll::Utils.has_liquid_construct?` 只做子串判断（<code>content.include?("&#123;%") || content.include?("&#123;&#123;")</code>），命中就渲染；Liquid 遇到未闭合的 <code>&#123;&#123;</code> 直接抛 `Liquid::SyntaxError` 让整个站点构建失败，成对的 <code>&#123;&#123; &#125;&#125;</code> 只 warning 但会静默吞掉那段文字。而 Jekyll 3.10.0 的 `render_with_liquid?` 已经不再读 front matter（对照 v3.10.0 的 `lib/jekyll/renderer.rb` / `convertible.rb` / `document.rb` 源码确认），`_config.yml` 的 `defaults: render_with_liquid: false` 在 GitHub Pages 上无效——「配置关掉 Liquid」是走不通的方向。另外 Pages 构建是一条独立的 `pages build and deployment` workflow，不在 PR 必过检查里，也没有任何测试/lint 规则检查文档里的 Liquid 定界符，所以 main 连续红 10 笔无人发现。

**修复：** 把 3 个文档里 8 处原样 <code>&#123;&#123;</code> 改成 HTML 实体（配对写 `<code>$&#123;&#123; &#125;&#125;</code>`）：`docs/ARCHITECTURE_BOUNDARIES_ZH.md` 1 处、`docs/ENGINEERING_LESSONS_ZH.md` 4 处（2 行）、`docs/TEST_COVERAGE_ZH.md` 3 处（3 行）；渲染结果与原文一致，Jekyll 的 `has_liquid_construct?` 不再命中。`AGENTS.md` 索引字节数随红线文件从 158715 同步为 158746（守卫 `agents_boundary_index_matches_the_boundaries_file` 当场抓到——这类「改红线顺手改索引」不能靠记性）。`docs/_config.yml` 保持原 exclude 不变、只加注释说明约定。新增守卫 `tests/doc_version_contract.rs::docs_never_feed_raw_liquid_delimiters_to_jekyll`：扫 `docs/` 下全部 `.md`/`.html`，遇到 <code>&#123;&#123;</code> 或 `&#123;%` 就按 `文件:行号` 列举报红；跳过目录**从 `_config.yml` 的 `exclude` 现读**（当前只有 `superpowers/`），删掉 exclude 会立刻因 `superpowers/` 的 18 处命中变红，不会静默放宽。同时登记为 `invariants.toml` id=79（auto，gate=test）。

**防复发：** ① **在 `docs/` 的 Markdown 里展示 GitHub Actions 插值/模板定界符一律写 HTML 实体**（`&#123;&#123;` / `&#123;%`），别写原样花括号——GitHub 与 GitHub Pages 渲染一致，而 Jekyll 不再把它当 Liquid。② **别再提议 `render_with_liquid: false`**：Jekyll 3.10.0 的 `render_with_liquid?` 不读 front matter，GitHub Pages 不认，只有改内容或把目录移进 `_config.yml` 的 `exclude` 才有效（后者会让页面不发布）。③ **`pages build and deployment` 是独立 workflow，PR 全绿不代表站点构建绿**：交付后要单独核对它的最近一次 run（`gh run list --limit 30 --json name,conclusion,headSha` 过滤 pages），别把五个必过 job 的 SUCCESS 当成整条发布链路的结论。④ 文档守卫要跟着配置走：本测试的跳过列表是解析 `_config.yml` 得到的，不是硬编码目录名。

**证据：** 失败 run 清单（`gh run list` + `headSha`）：`49882718504`（`ed6fe3d`）到 `49970681441`（`48fc699`）10 条连续 failure，上一条 `49879081730`（`1e13bad`，2026-12-16T19:01:22Z）为 success；`gh run view 49970681441 --log-failed` 第 189–191 行即上面的 Warning / Exception / `liquid-4.0.4/lib/liquid/block_body.rb:136`。Jekyll 判据取自 v3.10.0 tag 的 `utils.rb`（`has_liquid_construct?`）、`renderer.rb`、`convertible.rb`、`document.rb`、`configuration.rb`（经 `curl` 读 raw.githubusercontent.com，2026-12-17）。本地验证：`docs`（排除 `superpowers/`）<code>grep -E '\&#123;\&#123;|\&#123;%'</code> rc=1（零命中）；`cargo nextest run --all-features --test doc_version_contract` 9 passed（含新守卫）；`cargo nextest run --all-features` 2678 passed / 2 skipped；`./scripts/check-invariants.sh` 79 条（auto 78 / manual 1）。本地无法复现真实 Jekyll 构建（Docker 守护进程未运行、未装 jekyll gem），最终验收是合并后 `pages build and deployment` 在最新 main commit 上转绿。

## 2026-12-17 「十条 0 资产草稿就是历史事故形态」错了两次：便利命令只给第一页，同一个 tag 名可以是两个 release 对象

**现象：** main 上现存的记录里写着（#492 落地那笔 PROGRESS 条目）「`/releases` 列表里还压着 v0.4.44 / v0.4.41 / v0.4.40 / v0.4.39 四个同样 0 资产的草稿，正是 `release-asset-smoke.yml` 注释里写的那种历史事故形态。这是下一个待查项。」本轮去给「资产缺失时这把尺在 CI 侧会不会红」补取证，第一次挑靶子就发现这句定性是错的；而我第一次纠正它时写下的新句子（「已经没有『已发布且 0 资产』的了」）**同样**错 —— 一句错话当天被纠正成另一句错话。同一轮还有两次同类误判：`gh api …/git/ref/heads/docs/first-asset-smoke-run` 返回 404，我据此写下「远端分支已不存在」，真因是分支名里的 `/` 必须 URL 编码；第一次列 run 时把 `run_attempt` 读成 job 数，得出「那条 run 只有 1 个 job」的结论（碰巧对，但来源是错的字段）。

**根因：** 四条独立成因，共同表面症状是「工具给了一个自洽的答案，而我没问那是谁的答案」。

- **便利命令默认只返回第一页，且不告诉你它只给了第一页。** `gh release list` 输出一页加一个 `Draft` 标签，没有分页参数，也没有任何字段能区分「release-please 留下的空壳」与「已发布但资产丢了」。我按屏幕上那四行下了「四条历史事故」的结论；全量 `releases?per_page=100` 实测 **73 条 = 63 已发布 + 10 draft**，draft 那批是 v0.4.33–v0.4.44，我点名的四条只是第一页凑巧的四个。
- **GitHub 的 release 是「tag object + release 对象」两层，同一个 tag 名可以同时存在两条 release，两条 API 各自完全正确而返回的是不同对象。** `GET /releases`（列表）给出 v0.4.44 的 `draft=true / published_at=null / assets=0`，`GET /releases/tags/v0.4.44` 给出 `draft=false / assets=11`。取 `id` 才看清是两个对象：478639583（draft，created 18:05:51Z，`html_url` 指向 `releases/tag/untagged-0240611307c619d115fb`）与 478659239（已发布，29 秒后创建，`html_url` 指向真 tag）。而 **draft 不建 tag object**，所以 `untagged-<sha>` 是它的正常签名 —— workflow 注释和上一笔 PROGRESS 都把它当成了事故签名。本轮造的一次性草稿 v9.9.9 出来时同样长成 `untagged-*`、tag ref 查不到，等于现场复现并解释了这个形状。
- **REST 路径里未编码的 `/` 与「对象不存在」同形。** 带斜杠的 ref 名（`docs/first-asset-smoke-run`）必须写成 `docs%2Ffirst-asset-smoke-run`，否则命中一条不存在的路由，返回与「确实被删了」一字不差的 404。
- **同名 check 可以在同一个 commit 上并存相反结论。** 四条 dispatch 的 job 全叫 `reconcile`，都挂在 main HEAD `0617008` 的 check 列表上：两条 `success` 加两条 `failure`。按名字数一眼就是「main 有红叉」，而它们没有一条是真实回归 —— `reconcile` 根本不在分支保护的必过清单里（那五个是 `test` / `coverage` / `msrv` / `secret-scan` / `windows-smoke`）。

**修复：** 零代码改动，改的是怎么定性、怎么验、怎么落笔。

- 重新定义两种形状并写进 [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md) 的发布后回归段：事故形状 = **已发布且 0 资产**（现存 4 条：v0.4.8 / v0.3.1 / v0.3.0 / v0.1.0，自动化之前的早期发布，会让 `releases/latest/download` 404），空壳形状 = **draft 且无 tag object**（10 条，每条都有同名已发布对象带满 11 个资产，不进 `latest`、不影响安装链接，只是 `gh release list` 里十行噪音）。同一段明写「别顺手清那些 `Draft` 行」。
- 两条红路径各自在 GitHub 上实测，而不是只留本地合成目录：一次性空草稿 v9.9.9（run `50093719244`，第 7 步 `release not found` 软成 `::warning::` → 第 8 步打印「linux-amd64 资产不在」并 exit 0 → 第 9 步 `[release-smoke] 发现 11 处不符` 逐条 `缺资产` 以 rc=1 收口，含跟着 tag 变的 `moonpub-obsidian-plugin-v9.9.9.zip`；跑完 `gh release delete --yes`，复核 `/releases` 里 matching=0、`/git/ref/tags/v9.9.9` 404、全量 tag refs `grep -c v9.9.9` 得 0、draft 数回到 10、`latest` 仍 v0.4.58 / 11 资产），以及仓库现成的 v0.4.8（run `50095651193`，`draft=false` / `published_at=2026-10-29T14:41:19Z` / 0 资产，第 7 步打印的是另一句 `no assets to download`，同一个红出口，全程只读、不建不删）。
- 旧条目不改写历史句子，只打**同日补正的前向指针**（在 #492 那句后面接「这句按事故形态定性是错的，见同日那条」），原始错误保持可追溯；同时给上一条「已发布资产无人机检」的 边界 ① 补上四条 run 的收口。

**防复发：** 六条。① 任何「仓库里还有 N 条 X」都必须写明用的哪条 API，且数字来自全量分页（`?per_page=100` 或循环）—— `gh release list` / `gh pr list` 只能当入口，不能当账目。② 对同一个对象至少比对两条 API，分歧时以 `id` 定性，别挑「看着顺眼的那条」。③ 判绿绑 run id / job id 而不是名字；`workflow_runs` 的 `run_attempt` 是重试次数不是 job 数，job 数取 `/actions/runs/<id>/jobs` 的 `total_count`。④ 时间性结论一律带 UTC 时间戳：「v0.4.58 这条链是断的」在 15:14Z 成立、15:39Z 之后不成立 —— `build (aarch64-apple-darwin, macos-latest, macos-arm64)` 到 **15:32:09** 才拿到 runner（从同批起跑算排队约 31 分钟），构建本身只花 5m56s，`release` job 15:38:08→15:38:22 翻发布，整轮 success。**是慢不是断。** ⑤ 负向对照优先找仓库现成的历史形状（v0.4.8 完全只读就能验红），造东西是次选；造了必须当场删净并核残留（`/releases` matching、tag ref、draft 计数三处）。⑥ 空结果 / 404 / 报错先排除工具用法再下事实结论 —— 同轮还撞到 `gh api --jq 'input_line_number'` 这个 filter 不存在、`gh pr view --json mergeCommitSha` 字段真名是 `mergeCommit`（对象，取 `.mergeCommit.oid`）、`gh api` 默认走 pager 会把输出卡在 `(END)`（`GH_PAGER=cat`），三处都会伪装成「没有这个对象」。

**证据：** 计数 —— `gh api "/repos/qiaopengjun5162/moonpub/releases?per_page=100"` 交 `python3` 精算得 `total=73 / published=63 / drafts=10 / published_with_0_assets=4`；v0.4.44 两个对象 id 478639583（draft, 0 资产）与 478659239（published, 11 资产）。四条 run 全部 `workflow_dispatch` 打 `main`=`0617008`：`50091294694`（15:40:17Z→15:42:34，success，job `154437890256`，**不是我点的**，`triggering_actor` 是 owner 账号，本会话只读取证）、`50093023764`（15:48:20→15:48:56，success，job `154444042756`）、`50093719244`（15:51:34 起，failure，job `154446525915`）、`50095651193`（16:02:14Z 建，job `154453568397` 16:02:30→16:03:18，failure）。首跑那条链的排队与时长取自 `gh api repos/.../actions/runs/50081513207/jobs`。写回落在 PR #493（squash 落地 `b22656d`，父 `0617008`，`git diff <head> <landed>` 对四个文档路径为空），落地后 main 九项 check 全 `success`。本批为纯文档：`./scripts/lint-docs.sh --changed` 与 `typos` 在提交树实测绿，全量测试由该 PR 的 CI 覆盖。

**边界：** ① 「资产已上传但内容被截断」这一类至今没在 CI 上验过 —— 仓库里没有现成的坏资产可拿，只有本地合成的 `sha256` 场景。② v0.4.14 那条真实事故 release 已被删除，只能拿同形状的 v0.4.8 代替，任何文档都不许写成「在 v0.4.14 上验过」。③ `release: published` 自动点火仍未成立，首条绿是人工点出来的。④ 本轮全部结论绑定 qiaopengjun5162/moonpub 这一份仓库的当前 release 账目，换仓库或清过草稿之后 73/63/10/4 立即过期 —— 这正是前面几轮「引用数字前先确认它属于手上这棵树」的同一条。⑤ 十条空壳草稿要不要清是新增待办，属破坏性动作（删 release），至今未获授权，本批不动。

**可迁移的部分：** 取证工具返回的是「一个自洽的答案」，不是「一个足以定性的答案」。`gh release list` 那四行都是真数据，只是不是全部数据；把自洽当充分，结论就会在下一次取证时被推翻 —— 而这一次它已经先被抄进了 main 上的记录。凡是靠「我扫了一眼列表」得出的计数、状态或定性，落笔前要能回答两个问题：这个接口给的是全量还是第一页，以及它返回的对象是不是我以为的那个对象。

## 2026-12-18 刚扫码登录后第一次跳 `/new/skill-hub` 被 401 踢回登录页：登录「命中一次」不等于「落稳」

**现象：** 2026-12-17 真机首次跑 `moonpub xhs-skill-upload .workbuddy/skills/moonpub-wechat-publish ... --execute --headed`：`--headed` 下扫码后日志显示 `登录完成，已保存 15 条小红书 cookie`，落点 `https://creator.xiaohongshu.com/`；紧接着导航 `/new/skill-hub` 被重定向到 `https://creator.xiaohongshu.com/login?source=&redirectReason=401&lastUrl=%252Fnew%252Fskill-hub`，等 30s 找不到「上传Skill」按钮，报 `automation_failed`（退出码 1，`error/v1`）。同一份 `xhs-session.json` 立刻重跑，日志变成 `小红书登录态已恢复（https://creator.xiaohongshu.com/new/home）`，上传与提交一次成功。

**根因：** `xhs::wait_logged_in` 每 500ms 轮询 URL，**第一次**看到 `creator.xiaohongshu.com` 且不含 `/login` 就判定登录完成并返回；扫码后页面会先闪到创作者根路径 `https://creator.xiaohongshu.com/` 再跳 `/new/home`，`ensure_login` 在根路径这一刻就保存并离开，服务端会话尚未落稳。`xhs_skill::run_browser_flow` 随后的导航撞上 401 被踢回 `/login`，而 `click_upload_button` 只在页面里等按钮，既没识别「被踢回登录页」这个状态，也没有重放刚保存的 cookie 去重试。

**修复：** ① `src/xhs.rs`：新增 `LOGIN_STABLE_POLLS = 2`，`wait_logged_in` 改为连续命中「创作者域且非 `/login`」两次才返回（未命中清零重计），让登录态落稳后再保存会话；`restore_session` 提为 `pub(crate)` 供技能上传模块复用。② `src/xhs_skill.rs`：新增 `current_url`、`is_login_redirect`（创作者域且路径含 `/login`，大小写不敏感）与 `enter_hub`——首次导航后若检测到登录重定向，等 800ms 重放 `xhs::restore_session`（读 `xhs-session.json` 注入 cookie、回创作者首页、再等登录态）并重新导航一次；重放失败或第二次仍被重定向则返回带实际 URL 的明确错误，提示用 `--headed` 重新扫码。③ `click_upload_button` 超时文案区分「被重定向到登录页」与「页面正常但按钮未出现」。④ 单测 `login_redirect_detection_covers_the_real_401_bounce` 覆盖真实 401 重定向 URL、大写 `/LOGIN`、正常 `/new/skill-hub` 与 `/new/home`、`www` 域 `/login`、`about:blank`、空串。

**防复发：** ① 「已登录」是**时序稳定性判断**，不是单次 URL 采样：涉及刚扫码/save_session 的路径必须连续命中多次（`LOGIN_STABLE_POLLS`），只命中一次就离开会把未落稳的会话写进磁盘并让下一步失败。② 浏览器自动化遇到「导航后落到登录页」要把它当成可恢复状态而不是普通等元素超时：先重放已保存会话再导航一次，仍失败才要求人工重新扫码——用户刚扫完码被要求再扫一次，是修复没做完的信号。③ 判据写成纯函数（`is_login_redirect`）并加单测钉住真实 URL 形状，超时错误文案也要区分登录重定向，方便下次一眼定位。

**证据：** 同一命令先后两次真实运行日志（2026-12-17）：首次扫码后落点 `https://creator.xiaohongshu.com/`，导航被重定向到 `https://creator.xiaohongshu.com/login?source=&redirectReason=401&lastUrl=%252Fnew%252Fskill-hub` 并超时；立即重跑恢复落点 `https://creator.xiaohongshu.com/new/home`，页面返回 `submitted: true` / `outcome: "发布成功"`（zip sha256 `a111b8fe3446be041dd807b83f73c079e49f535a452b7b95e0833af443392387`）。代码侧：`cargo nextest run --all-features -E 'binary(moonpub) & (test(xhs_skill) | test(xhs::tests))'` 全通过（含新单测）。**边界**：新 `wait_logged_in` 与 `enter_hub` 的重放分支只有纯函数判据与局部单测，未故意制造「扫码后立即 401」真机场景重跑验证；真实执行成功那次走的是已落稳会话的恢复路径。

## 2026-12-18 本地 skill 直接投稿 RedSkill：展示名/中文简介不识别，`__pycache__` 会被打进公开 zip

**现象：** 用 `moonpub xhs-skill-upload` 预演 `~/.workbuddy/skills/` 下的本地 Agent Skill 时，绝大多数社区 skill 直接失败在「Skill 名称超出平台上限：21/15」或「Skill 介绍超出平台上限」：这些 skill 的 frontmatter 用 ASCII slug 作 `name`、用很长的英文作 `description`，可读中文名与中文简介分别写在 `display_name` / `description_zh`（或驼峰 `displayName` / `descriptionZh`），而命令只认 `name` / `description` / `version`。同时实测 `~/.workbuddy/skills/moonpub-photo-article/scripts/__pycache__/*.pyc` 这类 Python 缓存会被原样打进上传到公开平台的 zip；`.workbuddy/skills/moonpub-pr-merge` 还缺 `version`，正文里留着过时的门禁描述与 Python 片段。

**根因：** ① `src/xhs_skill.rs::parse_skill_md` 的 key 白名单只有 `name` / `description` / `version`，把社区常用的展示字段整段丢掉，`resolve_form` 只能退回超长的 slug；② `collect_files` 只跳过 `.git` / `__MACOSX` / `.DS_Store`，把工具生成的缓存当普通文件收进包；③ 校验失败信息只报「超出上限」，不告诉用户用哪个 flag 或 frontmatter key 能解。

**修复：** ① `SkillMd` 增加 `display_name` / `description_zh`，`parse_skill_md` 兼容 `display_name` / `displayName` / `description_zh` / `descriptionZh`（仍是轻量手写解析，不变成 YAML parser）；② `resolve_form` 默认优先级改为：名称 `--name` > `display_name` > `name` > 目录名，简介 `--intro` > `description_zh` > `description`，详细介绍仍取正文（`--details` / `--details-file` 覆盖）；③ `collect_files` 新增 `is_noise_dir` / `is_noise_file`，跳过 `.git` / `__MACOSX` / `__pycache__` / `.pytest_cache` / `.mypy_cache` / `.ruff_cache` 目录与 `.DS_Store` / `Thumbs.db` / `*.pyc` / `*.pyo` 文件；④ 名称/简介/详细介绍超限的报错追加「可用 --name / --intro / --details-file 覆盖，或在 frontmatter 写 display_name / description_zh」；⑤ 同步 `help.rs` notes、`COMMANDS.md`、`COMMANDS_ZH.md`、`ARCHITECTURE_BOUNDARIES_ZH.md`（`wc -c` 163683 → 164068，`AGENTS.md` 同步）与 `.workbuddy/skills/moonpub-pr-merge/SKILL.md` 的展示字段、`version: 1.0.0` 与过时内容。

**防复发：** ① 解析外部工具链常见的展示字段时，默认值优先级要归一成一条清楚的链并写进 help 与文档，不能只认自家写的 key；② 打包公开包前任何本地工具缓存都不该进入 zip，新增噪音类型时同步单测；③ 预演失败信息要能直接告诉用户下一步用哪个 flag / key，而不是只报超限数字。

**证据：** 新增单测 `parse_skill_md_reads_display_name_and_description_zh`、`frontmatter_display_fields_beat_slug_but_lose_to_flags`、`overlong_defaults_point_at_override_flags`，扩展 `directory_bundle_skips_vcs_noise_and_keeps_sorted_entries` 覆盖 7 类缓存噪音；`cargo nextest run --all-features -E 'binary(moonpub) & (test(xhs_skill) | test(doc_version_contract))'` 25 passed；`cargo run --bin moonpub -- xhs-skill-upload .workbuddy/skills/moonpub-pr-merge --tag 编程开发 --tag 效率工具 --json` 预演通过（名称 9 单位、简介 150 单位、详细介绍 7549 单位）。**边界**：只改本地预演/打包与默认值解析，真实页面提交分支未改；`~/.workbuddy/skills/` 其余 skill 的 preflight 仍可能因正文 >10000 单位失败，需要作者写精简版 `--details-file`。

## 2026-12-18 门禁只有一个 CI 调用点时 `check-gates` 对不到它：把排除表审计钉成常驻

**现象：** `.cargo/mutants.toml` 的零命中审计（`./scripts/mutants.sh --audit-exclusions`）自 #440 造出来以后，只在真人主动起变异轮时才被执行。坐标漂移已经发生六次（#332 / #336 / #345 / 2026-12-14 合 main / #427 的 `ai.rs` 批量 / #471 的 `mask_html_comment`），而 #471 那次能拦下来靠的是「有人恰好要跑变异轮」——工具在，但没人碰到它。影响面不是发布物，而是下一次变异轮的墙钟与结论：cargo-mutants 对「谁都没匹配上」的 `exclude_re` 一个字都不说，失配只表现为那批本该被排掉的变异体静默回到「待跑」。

**根因：** 与 2026-12-16 那轮修的「登记了 `coverage = selftest`、脚本也确实支持该标志，但没有任何 runner 调用过它们」是同一类缺陷的第二个变体。上一轮的解法是让 `check-gates.sh` 对账调用点，可它的对账范围是 `just check` 依赖链里的那 12 道门禁；本条审计故意不进 check 链（本地快速档不该为一棵树上的表装一次 cargo-mutants），于是它天然在审计者视野之外——把 CI 里那一行删掉，`just check`、CI、`check-gates` 三方全绿。

**修复：** 三处。① `build.yml` 的 `test` job 增加 `Mutation exclusion registry audited` 步，跑 `./scripts/mutants.sh --install --audit-exclusions`；挂进**步骤**而不是新 job，因为新 job 不在分支保护的必过清单（`test` / `coverage` / `msrv` / `secret-scan` / `windows-smoke`）里，红了自己不挡合并。版本仍单点钉在 `scripts/mutants.sh` 的 `PINNED_MUTANTS`，workflow 只写 `--install` 让脚本自己判装没装、版本对不对，不在第二处抄版本号。② `tests/gates_selftest_contract.rs` 新增 `the_exclusion_audit_is_wired_into_ci`（读真实 `.github/workflows/*.yml|yaml`）与它的非恒真伴侣 `the_flag_call_site_rule_is_not_vacuously_true`，登记为 `invariants.toml` id=80。③ 判据 `calls_with_flag` 按空白切 shell 词并要求全等，**不复用** `carries_selftest_token`：那个按「非字母数字」切 token，而 `--audit-exclusions` 自己就含 `-`，切完只剩 `audit` / `exclusions` 两段，`--audit-list` 这种根本不存在的写法也会被算成调用点——「标志拼错」与「标志没写」在门禁眼里就成了一回事。

**防复发：** 四条。① **新门禁落地前先回答「谁会对账它的调用点」**：`check-gates` 只管 `just check` 链，链外的一次性 CI 调用点必须由另一个执行者（nextest 契约测试）钉住，这是 2026-12-16 那条「诚实边界 ②」的正面兑现。② **接进 CI 之前先实测跨平台可行性，别用推断关掉风险**：Linux runner 的基线清单若与 macOS 不同，一条排除就可能 `hits=0` 被误报成死条目。做法是用一个四函数 scratch crate 验 `cargo mutants --list` 到底评估不评估 cfg——结果是 `#[cfg(windows)] pub fn only_windows` 在 darwin 上照样列出 5 个变异体（四个函数共 24 条，一个不少），即清单生成是纯语法阶段、不看目标平台；再逐条核对「带排除条目的文件 ∩ 带平台 cfg 的文件」这个交集（`src/bili/login.rs` 硬钉坐标在 `login_async` 体内而同文件唯一的 `#[cfg(unix)]` 在别处、`src/radar/scrape.rs` 的 cfg 从 1665 行起而七条坐标全部 ≤1048、`src/youtube/cli.rs` 的六个分支在函数体内部而条目匹配的是整函数替换），并确认全仓没有 cfg 门控的 `mod`。③ **行级判据必须剥掉行内注释**：注入回验第一次跑就抓出自己的新守卫是假绿——`run: echo ok  # ./scripts/mutants.sh --install --audit-exclusions` 是 YAML flow scalar，`#` 之后 GitHub 根本不执行，而只看「行首不以 `#` 开头」的判据仍算命中。补 `executable_part`（只在 `#` 位于行首或前面是空白时剥，不吃 `foo#bar`）后，同一条判据也回补到 `calls_selftest` / `calls_without_selftest`。④ **改一条工具型脚本的执行位置，要顺手对账所有写死它执行位置的文档**：本轮同时改掉六处「不在 CI」的过期说法（`.cargo/mutants.toml` 头注释、`AGENTS.md`、`scripts/mutants.sh` 头注释、`gates.toml` 的 `mutants-selftest` why、`docs/TEST_COVERAGE_ZH.md`、上一条的边界 ④），并把写死的成本数字换成可推导口径「条目数 + 1 轮 `--list`」。

**证据：** 本机（cargo-mutants 27.1.0）先在工作树基线 `e6496de` 上跑审计 `rc=0`，`exclude_re 审计：46 条（基线 11977 个变异体）——命中 45 / 死条目 0 / 在途 1 / 过期声明 0`，唯一在途是带 `@mutants-pending` 的 `xhs_package\.rs:674:12`；单轮 `--list` 两次各三轮实测并起来是 1.06–1.99 秒（逐轮原始值见下面的 operations 那条，墙钟不作门禁理由）。**并入 #498–#500 后整组数字在同一棵树上重跑了一遍**（树 = `origin/main` `c6d28b3` + 本笔）：审计仍 `rc=0`、仍 **46** 条 / 命中 **45** / 死条目 **0** / 在途 **1** / 过期 **0**，但基线从 **11977** 涨到 **11995**（上游那三笔把 `src/xhs_skill.rs` 撑大）——一条 `hits` 是相对当前清单算出来的，换树就要重跑，这就是「审计结论必须绑树」的实测理由。门禁全绿：`cargo fmt --all -- --check`、严格 clippy、`cargo nextest run --all-features` **2716 passed / 2 skipped**（并入后）、`check-invariants.sh` 80 条（auto 79 / manual 1，上限 2）且 `--selftest` 11 场景、`check-gates.sh` 12 道一致且 `--selftest` `rc=0`、`check-actions.sh` 53 处 `uses:` / 38 处插值、`check-clean` 2498 个生产函数 / 31 笔在册债（并入后）、`mutants.sh --selftest` 18 场景、`xhs-evidence.sh --selftest` 12 场景、`release-smoke --selftest` `rc=0`、`lint-docs.sh --changed` 3 files 0 issues、`typos` 与全仓 `taplo fmt --option reorder_keys=true --check` `rc=0`。注入回验 9 条全对（`target/inject-i3.py`，每条跑完按字节还原，末尾复核 `还原：字节一致=True 还原后 rc=0`）：

```text
OK   I0 基线（应全绿）: rc=0 红在=（无） 期望=全绿
OK   I1 删掉整步: rc=100 红在=['the_exclusion_audit_is_wired_into_ci']
OK   I2 flow scalar 行内注释: rc=100 红在=['the_exclusion_audit_is_wired_into_ci']
OK   I3 标志拼成 --audit-list: rc=100 红在=['the_exclusion_audit_is_wired_into_ci']
OK   I4 executable_part 掏空: rc=100 红在=['the_flag_call_site_rule_is_not_vacuously_true']
OK   I5 calls_with_flag 恒真: rc=100 红在=['the_flag_call_site_rule_is_not_vacuously_true']
OK   I6 calls_with_flag 恒假: rc=100 红在=['the_exclusion_audit_is_wired_into_ci']
OK   I7 全等改成子串匹配: rc=100 红在=['the_flag_call_site_rule_is_not_vacuously_true']
OK   I8 calls_selftest 行内注释判据失效: rc=100 红在=['the_call_site_rule_is_not_vacuously_true']
```

（harness 本身先错过两次：整组过滤词写成 `test(gates_selftest_contract)` 匹配不到任何测试，应为 `binary(...)`；基线那行用 `name == 'I0'` 比对，而场景名带中文后缀，于是绿的被判成 BAD。判据错了会让一次真实的假绿被读成红灯，反过来也一样。）

**边界：** ① 契约测试只证明 CI 文本里存在那行，不证明它真的执行过——执行证据是 CI 日志里那一步打出的 `cargo-mutants 27.1.0` 与审计结论行（同 id=76 的边界）；这条边界已由 #501 的 run 闭合：Linux runner 的 `test` job `154540975918` 第 18 步 `success`，日志打出 `cargo-mutants 27.1.0` 与「46 条（基线 11995 个变异体）——命中 45 / 死条目 0 / 在途 1 / 过期声明 0」，基线与本机在同一棵树上逐字相同——「清单不评估 `#[cfg]`」从 scratch crate 推断升级为双平台实测；再往 `exclude_re` 顶部注入一条谁都没匹配上的假坐标，同一步在 run `50122191562` 以 `exit 1` 收红（死条目 1、条目数 46→47、基线仍 11995），删掉注入又回到 `success`（run `50125080111`，46 / 11995 / 死条目 0）——三态齐全才叫「这一步真能挡合并」，只有两态时红也可能只是恰好挂了。落地 `9ae67d6`。② 审计判的是「每条至少命中 1」，不是「这条排除该不该存在」：坐标仍匹配着某个变异体、而那个变异体本不该被排掉时，它照样绿。③ 行级近似有已知的宽容面：脚本名与标志拆到两行（`with: args:` 那种列表写法）会被判否——那会让测试变红而不是静默放宽，是安全方向。④ 本轮没把审计挂进 `just check`，所以 `just fast` 仍不装 cargo-mutants；将来若挂进去，`gates.toml` 必须同步登记，否则 CI 判据与登记表分叉。

**可迁移的部分：** 「有工具」和「工具在关键路径上」是两件事，而后者的证明必须来自另一个执行者。给一条门禁写调用点对账时，先问它覆盖哪些调用点：新门禁如果故意不走那条链，它就是一个无人对账的孤儿——孤儿不会因为登记过就有人跑它。

## 2026-12-18 RedSkill「发布Skill」点击被悬浮气泡吃掉：无请求无 toast，还被当成发布成功

**现象：** 2026-12-18 用 `moonpub xhs-skill-upload .workbuddy/skills/moonpub-pr-merge ... --execute` 提交 v1.0.1 时，一度以为已经发布成功（页面里本来就有之前的「PR 冲突收口助手」V1.0.0）。临时 XHR 探针查明本轮根本没发出 submit 请求：`elementFromPoint` 在按钮中心坐标（537,556）命中的是右下角常驻悬浮气泡 `SPAN\|chat-fab-tip-content-text\|智能客服上线啦！…`，CDP 点击落到了气泡上。修好点击后「下一步」又被 `.skill-upload__next-btn-wrapper--disabled` 判成遮挡（按钮 disabled 时 wrapper 盖住按钮是正常状态）。真正发出 `POST /api/sns/v1/creator/red_skill/submit_skill_version` 后，平台返回 HTTP 200 `{"data":null,"code":4002,"success":false,"msg":"Skill ID 已被占用"}`，toast 先显示「Skill ID 已被占用」随后消失；旧判据只认固定文案「发布 Skill 失败」，于是白等 45s 超时，`last_state` 里的 toast 已为空，诊断丢掉了真实错误。同轮还发现：默认 profile 下 `page.goto` 有时 10s 内不回包、`browser.pages()` 第一拍可能为空；同一个 xhs profile 被其他进程占用时 Chrome 只吐 `SingletonLock: File exists (17)` / `ProcessSingleton`；`--json` 调用的 stdout 被登录进度 `println!` 污染。

**根因：** ① 可信点击只取 `getBoundingClientRect` 中心坐标就 `page.click(Point)`，没验证坐标上到底是谁；常驻悬浮气泡把点击截走，按钮完全收不到 click。② 成功的判断靠「页面里已经有这个 skill / 看到过旧 toast」，没有核对本次运行的请求或本轮新增 toast；失败 toast 被当成固定常量，且只读轮询当下的快照。③ `disabled` 状态和遮挡混判；浏览器 launch 错误裸出；结构化输出要求 stdout 只有一个 JSON 报告，但登录进度仍走 stdout。

**修复：** ① 新增通用页面助手 `FREE_POINT_HELPER_JS`，在控件矩形内 9 个点用 `document.elementFromPoint` 采样，命中控件自身或后代才返回坐标，全遮挡则返回 `tag|class|text` 摘要；`blocked_message` 统一报「『某控件』被页面悬浮元素遮挡（…），请关闭弹窗/悬浮气泡后重试」。上传按钮、原创单选、下一步、协议勾选、场景标签、发布按钮六处可信点击全部改走 `window.__moonpubFreePoint`；`disabled` 时探针直接返回 `blocked:false`，先把协议勾上/等按钮可用；`wait_next_ready` 改为 `NextButton::{Ready, Blocked, NotReady}`。② `classify_publish_state` 抽成可单测纯函数：成功仍只认 `发布成功` / `发布新版本成功`；toast 命中通用失败语义（`失败` / `错误` / `异常` / `占用` / `已存在` / `重复` / `无效` / `违规` / `不符合` / `不合规` / `必填` / `不能为空` / `请填写` / `请选择` / `请上传` / `请稍后` / `超时` / `不支持` / `超过` / `超出` / `已被` / `有误` / `请检查` / `请修改`）即 `Failed("平台返回发布失败提示：…")` fail-fast；`wait_result` 轮询期间累计去重 `seen_toasts` 传给 `result_timeout_message`，toast 消失后诊断仍保留曾出现的文案。③ `src/xhs.rs`：`xhs_launch_error_message` 把 `SingletonLock` / `ProcessSingleton` 翻成「profile 被占用，先关掉已开的自动化 Chrome 或加 `--temporary-profile`」；`open_browser` 等 pages 非空最多 50×100ms；`goto_creator` 超时/出错后追加 5s 限时的 `location.href` JS 兜底；登录与保存进度从 `println!` 改 `eprintln!`，保证 `--json` stdout 干净。④ 删除全部临时调试代码、临时探针脚本与运行日志。

**防复发：** ① 可信点击前必须用 `elementFromPoint` 验证坐标归属，不盲信矩形中心；遮挡报错要带遮挡元素摘要和可执行下一步；`disabled` 不算遮挡。② 平台反馈文案是数据不是常量：失败 toast 用语义关键词族识别并 fail-fast，诊断用轮询累计观测，不能只读最后一眼。成功结论必须有本轮的直接证据（页面成功 toast/接口响应），不能把页面里已有的历史对象当作本次结果。③ 常驻悬浮气泡/浮层是页面常态，新增自动化点击一律复用同一套页面助手；给用户的报错要能直接告诉他关掉什么再重试。④ 进度日志只走 stderr，保证 `--json` 与管道可用；浏览器启动错误翻成下一步动作。

**证据：** 2026-12-18 真机临时 XHR 探针：`POST https://edith.xiaohongshu.com/api/sns/v1/creator/red_skill/submit_skill_version` status=200，响应 `{"data":null,"code":4002,"success":false,"msg":"Skill ID 已被占用"}`；点击前 `elementFromPoint` 命中 `SPAN|chat-fab-tip-content-text|智能客服上线啦！…`。结论：**v1.0.1 未发布成功**；同一 Skill ID 已有 V1.0.0，用「上传 skill」新建表单填同 ID 会被平台拒绝，要更新需走已有 skill 的版本发布入口（尚未验证）。单测：`cargo nextest run --all-features --lib xhs_skill` 28 passed，含 `free_point_helper_and_probes_reject_obstructed_clicks`、`publish_state_classification_and_timeout_diagnostics_cover_all_branches`（覆盖「Skill ID 已被占用」等动态失败与累计 toast）、`upload_button_probe_matches_the_button_label_case_insensitively`；`src/xhs.rs` 的 `launch_error_maps_profile_lock_to_an_actionable_hint`。边界：通用点击助手与动态失败识别由单测加一次真实提交验证（该次被平台以占用拒绝）；默认 profile 的 goto 兜底未单跑真实复验；本轮未再发出新的 skill 发布。

## 2026-12-18 格式门禁登记的是 `--check`、跑的是写模式：恒真门禁可以同时出现在三处文档里

**现象：** `gates.toml` 里 `fmt` 与 `taplo-fmt` 都标 `coverage = "tool"`（含义是「工具本身对坏输入天然红，不需要人造样本」），`why` 分别写 `cargo fmt --all -- --check` 与 `taplo fmt --check`；可 `Justfile` 那两条 recipe 跑的是 `cargo fmt` 和 `taplo fmt --option reorder_keys=true`——写模式。格式化器把文件改对之后退 0，于是 `just check` 里两道「格式门禁」在任何一棵树上都不可能失败：它们不是弱门禁，是恒真门禁，而 `just check` 的依赖、`gates.toml` 的 why、CI 的步骤名三处都把它们描述成防线。附带一条：写模式 recipe 被 `just check` 跑过之后会静默修改工作区，`git status` 里多出没人要的 diff。

**根因：** 「登记表说什么」与「链上跑什么」之间没有任何机械对账。`check-gates` 当时只对账**成员集合**（`just check` 依赖 ↔ `[[gate]]` 名字双向一致）、coverage 取值、tier 与两链位置、`why` 字数——一个 gate 改名、改名后仍成对出现，它就满意；`why` 里写的参数从不去 `Justfile` 找。于是登记语义可以整段是假的，只要成员数对得上。跨工具看更明显：CI 的 `test` job 跑的是 `cargo fmt --all -- --check`（真实只读），pre-commit 的 taplo 钩子跑的是 `--check`（真实只读），只有 `just check` 这条链跑写模式——三个口径彼此分叉，谁也没被对过。

**修复：** 三处。① 把「修」与「卡」拆成两条 recipe：`fmt` / `taplo-fmt` 保留写模式并移出链（注释写明「只用来修，不用来卡」），新增 `fmt-check`（`cargo fmt --all -- --check`）与 `taplo-check`（`taplo fmt --option reorder_keys=true --check`）进 `fast` 与 `check`。② `gates.toml` 两条随之改名，`why` 写成实跑的那条，并把「CI 的 `test` job 至今没有 TOML 格式步骤，这一道当前只由本地链与 pre-commit 覆盖」写进 `why`——边界要写在登记表里，而不是让它看起来像已经挡住了。③ `src/bin/check-gates.rs` 增加机械规则：`coverage = "tool"` 条目的 `why` 里声称的每个 flag 都必须出现在该 recipe 的命令行里。判据是三个纯函数——`claimed_flags` 取位于串首/空白/反引号之后的 `-` 开头 run，`recipe_body` 只收 recipe header 下缩进的非注释命令行，`flag_claim_problems` 要求声称集合是命令行 flag 集合的子集，`recipe` 体为空时只报一条而不是每个 flag 一条。顺带把 `check()` 里那块 per-gate 校验抽成 `coverage_shape_problems`（加完 8 行后 `check()` 到 105 行，超了 `check-clean` 的 100 行预算，本仓口径是拆函数而不是往 `clean.toml` 记债）。

**防复发：** 四条。① **写模式的格式化器不许挂进门禁链**：一条恒退 0 的 recipe 登记成什么 coverage 都是装饰；要卡就另开只读那条，两条并存、职责分开。② **flag 声称必须落在命令行上，注释行不算**：`recipe_body` 丢注释与既有 `mentions_selftest` 同一套理由——注释不许替 recipe 担保它真跑了什么；夹具也得同形（`tests/gates_selftest_contract.rs` 的合成 `Justfile` 原本 `fmt` 体是 `cargo fmt`，新规则一上就让合成仓库变红，改成与真实 recipe 同形而不是放宽判据）。③ **扫描器边界要反向钉**：裸 `--` 是选项分隔符没有名字可核，`ret=-1` 这种贴在 `=` 后的连字符、`check-gates.sh` 这种带连字符的文件名都不是 flag 声称，否则一句没提参数的事实描述就能把门禁拉红；`a_tool_gate_without_flag_claims_tolerates_a_write_mode_body` 钉住「判据不是『recipe 里没有 `--check` 就红』」这条恒红风险。④ **改一条门禁的语义，顺手查它被描述的每一处**：本轮同时改 `Justfile` 注释、`gates.toml` legend、`AGENTS.md` 指向的红线（`ARCHITECTURE_BOUNDARIES_ZH.md` 新增一条，索引 208 → 209 条 / 165155 → 166838 字节，由 `agents_boundary_index_matches_the_boundaries_file` 对账）、`invariants.toml` id=81、`PROGRESS.md` 与本文件；`docs/wiki/**` 故意不改（见边界 ④）。

**证据：** 行为实测（taplo 0.10.0，一次性演示目录已删）：一份键序颠倒的 `demo.toml` 上 `taplo fmt --option reorder_keys=true demo.toml` 退 **0** 并把内容静默改成正确顺序，同一条漂移交给 `... --check` 退 **1**；全仓 12 个在册 TOML 在 `--check` 下本来就 rc=0（`just taplo-check` 实跑列出那 12 个文件），所以这道门禁是生而绿，不是被迫放宽。CI 侧证据是 main 的 `test` job `154586488097` 的 21 个步骤名里没有 TOML 步骤，只有 step 8 `Check formatting`。双向证据（树 = `origin/main` `0c61701` + `82ab201`，按字节还原后 `shasum -c` 一致）：把 `Justfile` 与 `gates.toml` 退回改动前形状，`./target/debug/check-gates .` 报 **3 条**（`fmt` 缺 `--all`、`fmt` 缺 `--check`、`taplo-fmt` 缺 `--check`）且 **rc=1**；还原后 rc=0 并报「12 道门禁与 check 链一致」。本机门禁全绿：`cargo fmt --all -- --check`、严格 clippy、`cargo nextest run --all-features` **2725 passed / 2 skipped**（基线 2721 + 本轮 5 条新单测，#503 另带 4 条）、`check-gates --selftest` **20 场景**（16 → 20，新增「退回写模式红 / flag 只在注释行红 / recipe 体清空红 / 不声称 flag 时不误伤绿」）、`check-invariants.sh` **81 条（auto 80 / manual 1，上限 2）** 且 `--selftest` 11 场景 rc=0、`check-clean.sh` **2509 个生产函数 / 31 笔在册债**、`check-actions.sh` 53 处 `uses:` / 38 处插值、`lint-docs.sh --changed` 0 issues、`typos` 与 `git diff --check` 干净、全仓 `taplo fmt --option reorder_keys=true --check` rc=0。

**边界：** ① 新规则只证明「`why` 声称的 flag 出现在该 recipe 的命令行里」，不证明该 flag 语义正确，也不证明那条 recipe 真被执行过——执行是 `just check` 与 CI 的事。② 作用域只有 `coverage = "tool"`；`selftest` / `runner` 条目的 `why` 里提到 flag 不在对账范围，那里靠各自的 `--selftest` 与调用点对账。③ `taplo-check` 目前只在本地链与 pre-commit 上，CI 的 TOML 步骤是下一笔（`scripts/taplo.sh` 钉 `tamasfe/taplo` tag `0.10.0`、用预编译资产 `taplo-linux-x86_64.gz`，避开 `cargo install` 的编译耗时与 formatter 版本漂移）。④ `docs/wiki/**` 是 `moonpub wiki import` 的生成快照：`质量保证/发布闸门.md` 的 front matter 记着 `gates.toml: 8629beb3…`、`src/bin/check-gates.rs: 43e56c0e…`，与当前树的 `7d028e8b…` / `edc7e38c…` 早已不同，该目录自 `77c8636`（#369）起未再更新，2026-12-16 的调用点规则也不在里面——在冻结的生成物里改一行会让人误以为它是活文档，所以本轮不动它，活口径以 `AGENTS.md` → `ARCHITECTURE_BOUNDARIES_ZH.md` 为准。⑤ 结论与树绑死：`20 场景 / 81 条 / 2725 条测试 / 12 道门禁` 都是这棵工作树上的数字，换一棵有别的改动的树要重跑。

**可迁移的部分：** 一条门禁的可信度不由它被写了多少次决定，而由「有没有另一个执行者去核对它说的那件事」决定。登记表、CI 定义、本地链三处各自描述同一道门禁时，只有把它们对账的第四方存在，描述才会被钉住；否则最诚实的一份是工具的实际退出码，而它不在任何评审视野里。

## 2026-12-18 release-asset-smoke 在 Linux runner 上 `--selftest` 编译 SIGILL：job 漏了 `RUSTFLAGS: ""`

**现象：** 发完 v0.4.59 手动跑 `release-asset-smoke.yml -f tag=v0.4.59`（run 50242115435），reconcile job 的「Prove the ruler goes red」步（`./scripts/release-smoke.sh --selftest`）在编译阶段以 `(signal: 4, SIGILL: illegal instruction)` 退出 101；同版本 release workflow 的 5 平台构建与 11 个资产上传全绿，本地下载发布资产跑 `init` → `new` → `render` → `check` 也通过。

**根因：** `release-asset-smoke.yml` 是仓库里唯一会编译 Rust、却没有显式 `env: RUSTFLAGS: ""` 的 workflow job。`.cargo/config.toml` 里的 `target-cpu=native` 被带进 ubuntu runner 的编译命令（日志可见 `-C target-cpu=native`），生成的构建脚本/宏执行时遇到 CPU 不支持的指令直接 SIGILL。AGENTS.md 早已在 CI 规矩里写明「所有会编译 Rust 的 CI job 必须显式写 `env: RUSTFLAGS: ""`」，这个后加的 job 没有照抄。

**修复：** 给 `reconcile` job 的 `env` 增加 `RUSTFLAGS: ""` 并注明原因；不改 workflow 其它逻辑。

**防复发：** 新增会编译 Rust 的 CI job 一律从 `build.yml` / `release.yml` 照抄 `env: RUSTFLAGS: ""`；只看 release workflow 全绿不够，链外的事后对账 workflow 也必须真跑一次，否则这类配置缺口要等发版后才发现。

**证据：** 失败 run 50242115435 的 reconcile 日志末尾：编译命令行带 `-C target-cpu=native`，随后 `signal: 4, SIGILL: illegal instruction`、`Process completed with exit code 101`。本地对 v0.4.59 发布资产（`releases/latest/download/moonpub-macos-arm64.tar.gz`）校验 sha256 并跑 `--version`（`moonpub 0.4.59`）、`--help`、`init`/`new`/`render`/`check` 均通过。

## 2026-12-21 无 GPU 环境下 chromiumoxide 页面恒停在 chrome-error：X/YouTube 发帖必失败

**现象：** 用 `twitter-publish --execute` 补发三条积压推文时，Chrome 能启动（2s）、页面报「已加载」（4s），但 URL 一直停在 `chrome-error://chromewebdata/`，发帖框永远等不到，120 秒超时后回执 `PackageReady`。同一台机器上手动用 `/Applications/Google Chrome.app/.../Google Chrome --no-sandbox --disable-gpu --user-data-dir=<同一 profile>` 打开 x.com 却能正常加载并读到主页推文。沙盒内外（`dangerouslyDisableSandbox`）跑 moonpub 都失败，因此不是外层沙盒，而是 moonpub 启动的 Chrome 自身。

**根因：** `src/twitter_publish.rs` 与 `src/youtube/browser.rs` 的 `BrowserConfig` 都调了 `.no_sandbox()` 和 `.disable_default_args()`，但没有 `disable-gpu`。第一版手动 Chrome 的 stderr 给出了关键线索：`GPU process exited unexpectedly: exit_code=6` 反复重启，最后 `GPU process isn't usable. Goodbye.`，同时 `Network service crashed or was terminated, restarting service` 也在刷——GPU 进程在无 GPU 的容器/沙盒里崩溃会连带拖垮 network service，页面因此恒为 chrome-error。手动启动那次之所以成功，正是因为它多了 `--disable-gpu`（外加 `--disable-software-rasterizer`）。

**修复：** 在两个模块的 `BrowserConfig.args([...])` 里、`disable-dev-shm-usage` 之后各加一项 `disable-gpu`（chromiumoxide 会自动补 `--` 前缀，这里只写裸参数名），并注明「无 GPU 环境里 GPU 进程崩溃拖垮 network service」的原因。

**防复发：** 新增任何基于 chromiumoxide 的浏览器通道（CDP 发帖 / 上传 / 抓取）时，从既有通道照抄启动参数清单，重点核对 `no_sandbox` + `disable-gpu` 是否成对出现；排查「页面加载成功但内容为空 / URL 是 chrome-error」时，先用 `probe` 看 URL，再对比手动 Chrome 加 `--disable-gpu` 能否加载，能则直接定位到启动参数，别浪费时间猜登录态或页面改版。

**证据：** 修复前 `MOONPUB_TWITTER_PROXY=... moonpub twitter-publish --text "自检" --probe` 跑 45 秒，`url=chrome-error://chromewebdata/`、`dom=189 bytes`；只加 `disable-gpu` 后同一条命令 11 秒完成，`url=https://x.com/compose/post`、`dom=10038 bytes`。随后三条积压推文用修复版真发成功：数学证明 `2134865297354158525`、物联网 `2134865330161975573`、读书 `2134865361275351364`，三条均截到 `CreateTweet` 响应、文字回读一致，主页可见。验证：`cargo test --lib` 2596 passed / 2 ignored、集成测试全绿、clippy `-D warnings`、fmt、`check-invariants.sh` 85 条。

### 2026-12-21 微信 40164 从 `push_failed` 拆成专属码与本地状态：诊断只读、不自动重试、不伪装 `current_ip`

**现象：** 默认 appsecret 通道遇到微信 `40164 invalid ip` 时，`--json` 与文本模式都报成通用的 `push_failed`（退出码 1）：`error/v1` 里没有结构化的 `current_ip` / `drift_detected` / `suggested_actions`，`next_step` 指向 `moonpub wechat-health`（而它默认会开浏览器重探，重探结果并不是本次错误里的 IP）；`wechat-image` 即使配置了 `[wechat].auth_method = "cookie"` 或 `WECHAT_AUTH_METHOD=cookie` 仍按 appsecret 去调 `/cgi-bin/token`；`moonpub doctor` 没有每命令通道矩阵，也没有本地白名单诊断；`moonpub wechat-health` 默认就做浏览器探测，只想看本地状态也得启动 Chrome；`expected_egress_ip` / `whitelist_policy` 写错值时没有专属错误码，混在通用失败里。

**根因：** 微信多条命令共用一条「失败即 `PushFailed`」的分类；40164 是「出口 IP 不在白名单」的账户配置问题（处置是加白或换通道），与网络抖动、签名错误、凭据错误完全不同，却搭同一退出码和同一 `next_step`；通道判定散落在调用点，贴图命令没有接入 `COOKIE_AUTH_COMMANDS` 矩阵；本地缺少落盘的白名单事实来源，诊断只能临时联网或开浏览器；也没有可安全删除、损坏可降级的本地状态与回执。

**修复：** ① 新增纯叶子 `src/wechat_whitelist.rs`（只依赖 std/serde/fs2/tempfile，不 `use crate::`、不认识 `AppError`）：状态 `.moonpub/wechat-whitelist-state.json`、回执 `.moonpub/wechat-whitelist-receipts.jsonl`（滚动 50 条）、短锁 `wechat-whitelist-state.lock`（等锁上限 150ms，拿不到只提示不阻塞主命令）、损坏转存 `wechat-whitelist-state.corrupt-<epoch>.json` 并降级为不可读；`current_ip` 只允许来自本次 40164 错误文本或用户输入，成功只清 `whitelist_blocked` 不臆造新 IP，`whitelist_policy` 默认 `guide` 永不启动浏览器。② `src/whitelist_runtime.rs`：`FailurePhase::{BeforeSideEffects,AfterSideEffects}`、`run_with_confirmed_retry`、`record_block_on_failure` / `record_success_for_command` / `record_mark_added`；40164 永不自动重试，仅 TTY（stdin+stdout 都是 TTY）且非 `--json` 且 `BeforeSideEffects` 时问一次（`y` 同一操作最多重试一次、`m` 只写 `user_marked_added_at` 不解除阻塞、`n` / 回车 / EOF / 其它都按否）；非 TTY、`--json`、`AfterSideEffects` 都不提示不重试。③ `src/error.rs` / `src/protocol/error.rs`：新增 `AppError::WechatIpWhitelist` 与 `AppError::InvalidConfig`，对应 `ErrorCode::WechatIpWhitelistBlocked`（`wechat_ip_whitelist_blocked`）与 `ErrorCode::InvalidConfig`（`invalid_config`），`ALL` 40→42，退出码都 78；`error/v1` 版本号不变，只在 40164 时追加 7 个可选字段 `errcode` / `current_ip` / `channel` / `configured_auth_method` / `retryable` / `drift_detected` / `suggested_actions[]`（`suggested_actions[].kind` 固定顺序 `stabilize_egress`（仅检测到漂移时）→ `add_to_whitelist` → `rerun_command` → `switch_channel`，不适用项省略；`configured_auth_method` 取 toml/默认值、不含 env 覆盖），`next_step` 优先安全重建的原命令、否则 `moonpub doctor`，绝不只指 `wechat-health`，所有动作命令过 `executable_next_step`；`lesson()` 继续指向既有 `### 微信 IP 白名单失败可能来自公网出口漂移` 标题（不改名）。④ `src/config.rs`：`resolve_channel` 作为 8 个命令的通道矩阵单一事实源（`WECHAT_CHANNEL_COMMANDS` 与 `COOKIE_AUTH_COMMANDS`），`resolve_whitelist_settings` 校验 `[wechat] expected_egress_ip` / `whitelist_policy` 与 `WECHAT_EXPECTED_EGRESS_IP` / `WECHAT_WHITELIST_POLICY`，非法值报 `invalid_config`。⑤ `src/wechat_image.rs`：Phase 1 在 cookie 下于 `/cgi-bin/token` 之前明确报 `cookie_auth_unsupported`（退出码 78、零 HTTP、不回落 appsecret），替代路径为 `moonpub test-yulan --tupian --title <title>` 与 `moonpub publish-tupian --title <title>`；Phase 3 前不加入 `COOKIE_AUTH_COMMANDS`。⑥ `src/protocol/doctor.rs` / `src/cdp.rs`：`doctor` 与默认 `wechat-health` 只读本地（零 HTTP / 零 CDP / 零浏览器），`wechat-health --headed` 才走既有浏览器探测并标 `session_source="browser"`；`doctor` 追加 `wechat_channels[]` 与 `whitelist`，既有文本行与 `warnings` 条数保持环境无关。⑦ 入口按 D11 退化：不新增 `wechat-whitelist` 命令，`m` 交互在入口层实现，清空本地状态走文档删除 `.moonpub/wechat-whitelist-state.json`（保留回执，不触碰远端账号配置）；`doctor` / `wechat-health` / README / COMMANDS 同步清空指引。

**防复发：** ① 平台账户配置类失败（IP 白名单、cookie 覆盖）不复用通用通道失败码，退出码要能指导处置（改配置/换通道 → 78 而非 1）；② `error/v1` 新字段一律可选且仅适用时出现，非 40164 失败逐字保持旧形状（`tests/json_error_contract.rs` 盯住）；③ `current_ip` 等外部事实现场值只能来自本次平台响应，不能用配置、历史或主机探测值冒充；④ 诊断命令默认只读本地，要联网、起浏览器必须显式 flag；⑤ 有副作用之后不提供重试，重试只允许在入口副作用之前并受 TTY/非 JSON 门控；⑥ 本地状态文件可删除、损坏降级转存不覆盖，绝不从中回显坏文件内容或凭据；⑦ 这些约束已登记为 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的 `## 微信 IP 白名单（wechat_whitelist）` 6 条红线（索引 215 条）。

**证据：** 本地单测与二进制契约测试：`tests/wechat_whitelist_contract.rs` 13 条（doctor/wechat-health 零 HTTP/CDP、状态缺失/阻塞/成功/损坏区分、`warnings` 条数不随环境/状态变化、8 命令通道矩阵、非法配置 `invalid_config`、`wechat-health` 默认只读与 `--headed` 探测、诊断不泄漏凭据、`wechat-image` cookie 零请求 78 与默认 appsecret 请求序列不变）、`tests/whitelist_runtime_contract.rs` 13 条（成功清阻塞、状态写失败不改退出码、非微信命令不碰状态、TTY y/m/n 解析、40164 单次确认重试、二次失败不再问、`AfterSideEffects` 不重试、非 TTY/`--json` 不提示不重试且只发 1 次 `/cgi-bin/token`、JSON 7 可选字段与动作顺序、状态/回执无凭据、文档清空路径与删除行为）、`tests/json_error_contract.rs` 新增顶层形状/非 40164 省略、42 码注册表与 `next_step`/`lesson`、`invalid_config`/`cookie_auth_unsupported` 退出码 78；`src/wechat_whitelist.rs`、`src/protocol/error.rs`、`src/whitelist_runtime.rs` 内单测；全量 `cargo nextest run --all-features` 通过。**诚实边界：** 以上均为本地模拟端点与二进制契约验证，未使用真实公众号账号复现 40164（**真实账号人工验收：未执行（待用户环境验证）**，步骤见 `docs/WECHAT_REGRESSION_CHECKLIST_ZH.md`）；Phase 2 半自动辅助与 Phase 3 cookie 贴图未实施。

## 2026-12-21 门禁登记表可以「整段改弱而全绿」：借鉴 factseal 把 gates.toml 语义指纹冻结进 gates.lock

**现象：** 吸收 factseal（鉴真·合规闸门，MIT，HEAD `9481bec`）时，它 `crates/xtask` 的 `gates_verify` 让我们注意到本仓 `check-gates` 的一个缺口：它只对账「`just check` 依赖 ↔ `gates.toml` 条目」的成员集合、coverage/tier 合法性与 why 长度、selftest 调用点、tool 条目的 flag 声称，但从不检查这张表相对上次审查有没有被改过语义。把某道门禁的 `coverage` 从 `selftest` 改成 `runner`、把 `why` 里「怎么证伪」的约束整段改写、或把 `tier` 换个位置——只要名字集合仍与 Justfile 对得上，`./scripts/check-gates.sh` 照样打印 `OK：12 道门禁与 check 链一致、均有覆盖方式`。登记表本身就是防线声明：审阅者靠 diff 看见改动，可 diff 是人工动作，门禁链里没有任何东西拦它。

**根因：** 「登记表内容」与「审查过的登记表」之间没有可机检的锚点。成员一致、字段形状合法只证明这张表现在**自洽**，证明不了它还是上次被评审的那张表；`gates.toml` 谁都能改，改完 CI 全绿，等于把安全边界交给 diff review 一条路径。

**修复：** 按 `factseal_absorption` 规格 2.8 第 25 条移植 factseal 的 `gates.lock` 思路，但用本仓字段重写（不照搬其 19 字段门禁模型与服务端/形式化工具链）：① `src/bin/check-gates.rs` 新增 `gates_fingerprint`——把 `load_gates` 解析后的每道门禁五字段 `name/coverage/script/tier/why` 规范成一行、按行排序、SHA-256（只认解析后语义，条目顺序/注释/空白不参与；`why` 纳入是因为它参与 flag 声称守卫，删改它同样能绕过检查）；② 根目录新增 `gates.lock`（`{"schema": 1, "sha256": "<64 hex>"}`），由 `./scripts/check-gates.sh --freeze` 生成；③ `check()` 新增 `lock_problems`：缺锁、读不出、非法 JSON、schema 不是 1、sha256 形状不对或指纹不符，全部 fail-closed 报红（exit 1）并提示审查后 `--freeze`；`--freeze` 尊重 `--root`，空仓库仍走 BadInput exit 2；④ `--selftest` 矩阵新增 `lock_cases` 5 条（改语义不重冻结红 / 缺锁红 / 非法 JSON 红 / 伪造 sha 红 / 重冻结后绿；20→25 场景）；`tests/gates_selftest_contract.rs` 的 `synth_repo` 改走真实二进制 `--freeze` 写锁，新增两条二进制契约（改语义→红→`--freeze`→绿→删锁→红；只加注释/空白仍绿）；登记 `invariants.toml` id=86。真实仓库 `gates.lock` = `a700346f...`（12 道门禁）。

**防复发：** ① **门禁表是防线声明，形状自洽 ≠ 审查过**：任何「登记表本身决定检查是否生效」的机制都需要一份独立的冻结锚，否则「改弱登记表」在链上看不见；② **指纹取解析后的语义而不是文件字节**：否则加一行注释也要重新冻结，锚点会因噪声天天响而被绕开（反向用 `gates_lock_fingerprint_is_semantic_not_bytewise` 钉住）；③ **纳入指纹的字段要覆盖所有能改变判定的字段**：本仓 `why` 参与 `flag_claim_problems`，漏掉它就留了「删掉 why 里那半句声称」的旁路；④ **重冻结必须是显式动作**：`--freeze` 单独 flag、不自动写入，检查路径绝不顺手更新锁；⑤ 同一轮的 factseal 上游实证顺手记两条不要照搬的形状：其 `release-assess` 快照绑定候选提交 `050d1af`，而刷新快照的提交 `9481bec` 自己成了新 HEAD，于是 HEAD 上重跑 `release-assess` 在干净树上仍报「未就绪」（evidence/manifest/provenance 全 stale、deployer-signoff / third-party-assessment / production-runtime-readiness 三项 fail）；其 `xtask experience-index --check` 在干净克隆上因 `.codeartsdoer/.gitignore` 忽略 29/30 经验源文件而红。**边界**：① `gates.lock` 只证明「相对上次显式冻结没有静默改动」，不证明改动本身正确，也不阻止有权限的人改表后顺手 `--freeze`——它把改动变成显式且可查的一步，不是双人复核；② `check-gates.sh` 仍不进 `just check` 链（审计者自审无限递归），`gates.lock` 校验同样只在 `check-gates` 与 nextest 契约里生效；③ 本轮未吸收 factseal 其余能力（回执封签 / 台账哈希链 / 策略只能收紧 / 命令护栏 / 承诺台账等，见 `.codeartsdoer/specs/factseal_absorption/spec.md` 27 条需求，当前 1/27 落地）。

**证据：** 2026-12-21 在 worktree `target/wt-factseal-adopt`（基点 `origin/main` `18ede96`，Cargo 0.4.64）实测：`./scripts/check-gates.sh` → `OK：12 道门禁与 check 链一致、均有覆盖方式、gates.lock 指纹一致`；`--selftest` → **25 场景全通过**；`cargo test --bin check-gates` → **28 passed**；`cargo nextest run --all-features` → **2971 passed / 2 skipped**；`cargo nextest run --all-features --test gates_selftest_contract` → **13 passed**；`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 干净；`cargo fmt --all -- --check` 干净；`./scripts/check-invariants.sh` → 86 条（auto 85 / manual 1，上限 2），`--selftest` 11 场景；`./scripts/check-clean.sh` → 2896 个生产函数、在册债 29 笔；`taplo fmt --option reorder_keys=true --check invariants.toml` 通过。factseal 侧实测（clone HEAD `9481bec`，MIT）：`factseal-xtask proof-check` 28 承诺/59 证据/20 Kani harness/18 Lean 定理全有据可查、`--selftest` 7 变异体全拦；`gates ci --list` 22 道门禁；`release-assess --offline --scope production` 在 HEAD 上 rc=1（见防复发⑤）。**诚实边界：** 本轮未提交、未开 PR；真实账号/外部服务零接触；`gates.lock` 只有本仓一份，不涉及其他平台。

## 2026-12-23 真实仓库的旧台账让 `retention scan` 整体 fail-closed（rc=65）：判定失败应降级为「待人工判定」而不是整单停摆

**现象：** M4 收口在真实仓库跑 `moonpub --json --articles . retention scan --root writing/operations`，返回 rc=65（`build_failed`），错误指向本地 `.moonpub/publish-ledger.json` 是旧格式（无审计链、已读入 38 条）——`retention` 在自家仓库完全不可用，连「哪些派生件可清理」的只读盘点都拿不到。这个 fail-closed 是 M2 为「不删已发布文章」刻意加的，但把「台账不可信」和「不能做判定」混成了同一个结果。

**根因：** 引用保护的输入（publish-ledger + feedback）不可信时，`runtime_evidence_slugs` 直接 `Err`，整张扫描报告都不生成；规格 §4.2.2 要的却是「判定失败时把条目标记为待人工判定，而不是默认归入丢弃或默认通过」。而且旧格式台账并非读不出——`Ledger::load` 已经带 warning 读入了 38 条，只是没有审计链：把它当作零引用会误删已发布文章，把它当作整单失败又让工具在存量仓库里永远打不开，两个极端都错。

**修复：** 方案 A——① `classify::downgrade_untrusted_ledger` 只把 `Discard` 候选改判 `Manual`（`reason=None`、`basis=manual.ledger-untrusted`），Obsidian/Git 保护档不动；② `runtime_evidence_slugs` 改为返回 `(slugs, warning)`，已读入的 38 条仍用于引用保护（旧台账里 `published` 的 `post-1` 仍判 `obsidian/published`）；③ 报告 JSON、`--json` 载荷与文本输出带可选 `ledger_warning`（`skip_serializing_if = "Option::is_none"` 保持旧契约）；④ `retention_apply` 在重算引用发现台账不可信且报告含**任何** `Discard` 项时整单 `BuildFailed`（`publish ledger cannot be trusted for deletion: ...`），报告无丢弃项则零删除成功——即使 scan 来自台账可信时期、apply 时台账退化也不删。

**防复发：** ①「判定失败」与「不能给结论」分开建模：不可信输入要产出可读的降级结论 + 显式 warning，不是把整条只读链路打死；② 降级只降最危险的那一档（`Discard`→`Manual`），不要顺手把已读入条目当零引用——「读取带 warning」不等于「没有数据」；③ 写操作端必须再独立校验一次不可信信号，不能只信扫描时快照（用 `apply_refuses_discard_report_when_ledger_becomes_untrusted` 钉住「报告里已有 Discard 但 apply 时台账退化」的时序差）；④ 新增可选 JSON 字段一律 `skip_serializing_if = "Option::is_none"`，避免污染旧契约测试；⑤ 插桩覆盖率运行出现与本切片无关的并发偶发失败时，先单独跑该测试确认再重跑整轮，不要把它当成本轮引入的回归，也不要改测试绕过。

**证据：** 2026-12-23 实测：真实仓库 `moonpub --json --articles . retention scan --root writing/operations` → **rc=0**、`totals={git:0,obsidian:50,discard:0,manual:0}`、`total_items=50`、`ledger_warning`「发布台账 ... 是旧格式（无审计链）：已读入 38 条，下一次写入会补建审计链」；`cargo nextest run --all-features` → **3267 passed / 2 skipped**（旧 3263 + classify 1、retention 2、contract 1）；`cargo nextest run --all-features --test wechat_whitelist_contract` 单独 13/13 通过；`check-clean` 3552 / 28、`check-invariants` 89、`check-gates` 14、`lint-docs --changed` 0 issues、obsidian-plugin 24 tests + build OK；`evidence.json` 重录于 `4a2f61d`（3267 passed、行覆盖 81.69%、`source_hash=f36fd2ff…`、`recorded_at=2026-12-23T09:43:08Z`）。**诚实边界：** 真实 `writing/operations` 范围本轮没有 Discard 项，降级与 apply 拒绝由临时夹具测试证明；未加台账迁移命令。

## 2026-12-23 nonblocking listener accept 出的 socket 在 macOS 上继承 O_NONBLOCK：YouTube 授权回调与微信测试夹具都读到空串

**现象：** ① YouTube 授权回调 `youtube::auth::wait_for_callback` 在浏览器先建连、请求行稍后才到时会返回空串，回调解码拿不到 `code` / `state`；② 微信契约测试夹具 `tests/wechat_whitelist_contract.rs::record_one` 偶发把一次请求记成空条目（`" "`），高负载并行全量里 `wechat_image_default_appsecret_flow_stays_unchanged` / `wechat_image_env_override_of_toml_cookie_still_uses_appsecret` 随机红，三次阻塞 `evidence.sh record`。

**根因：** `TcpListener::set_nonblocking(true)` 之后 `accept()` 返回的 `TcpStream` 在 macOS 上继承 `O_NONBLOCK`；连接刚被 accept、客户端请求字节还没到时 `read` 立刻返回 `WouldBlock`。`read_request_line` 用 `stream.read(&mut byte).unwrap_or(0) == 1` 当循环条件、`record_one` 用 `stream.read(&mut buf).unwrap_or(0)` 当读到的字节数，都把这次空读当成了「请求为空」而不是「还没读到」。负载高、客户端进程被调度延后时才发作，所以单跑通过、并行全量偶发红。

**修复：** 两处都在读之前显式 `stream.set_nonblocking(false)`（与 `src/mock_wechat.rs`、`src/lib.rs`、`tests/whitelist_runtime_contract.rs` 已有做法一致），超时仍由 `set_read_timeout` 约束；`record_one` 同时改为最多读 8 块直到首行出现换行，避免首包被分段时首行为空。回调用例新增 `wait_for_callback_reads_a_request_that_arrives_after_accept`（客户端建连后 sleep 300ms 再发请求行），在旧实现下稳定返回 `""` 而红、修复后返回完整请求行。

**防复发：** ① 任何用 `set_nonblocking(true)` 轮询 accept 的测试桩/回调服务器，必须在读之前显式 `set_nonblocking(false)`，不能信任平台不继承该标志；② 「读失败」与「读到空」不能用 `unwrap_or(0)` 混成一个值；③ 夹具的随机红要先查是否把 `WouldBlock` 静默当成了空数据，别先用重试掩盖。

**证据：** 探针实测 macOS 上 nonblocking listener accept 出的 stream 立刻 `read` 返回 `Err(WouldBlock)`；新用例在旧实现上 `left: "" / right: "GET /?code=CODE123&state=XYZ HTTP/1.1"` 失败（0.31s），加 `set_nonblocking(false)` 后 0.317s 通过；`tests/wechat_whitelist_contract.rs` 13 passed；修复后全量 `cargo nextest run --all-features` 通过。

## 2026-12-24 公众号正文「背景像铺了一层」且字号断层：浅色主题底色必须纯白 + 正文字阶统一 16px

**现象：** factseal 文章（`theme: blueprint`）推到公众号草稿后，用户反馈「排版不好」「背景很突兀，感觉有一层」。核对渲染 HTML：① 根 `<section>` 带 `background:#f5f8ff`，在微信里满屏铺开后是版心中央一整块浅蓝色带；② 同一屏四种字号——根容器 15px + `letter-spacing:0.05em`、段落 16px、列表/引用/callout 15px、concept-card 13–14px；③ blueprint 行内代码是深藏青底（`#102a43`），在浅蓝底上像一个个补丁，整篇近十处命令全成块；④ 文末 `<sub>…</sub>` 原生 HTML 被安全转义，页面上直接印出 `&lt;sub&gt;` 字面量。

**根因：** `src/theme.rs` 此前只给 mist / paper-red 两个主题按「微信满屏铺开不能垫色」修过纯白底，其余 21 个浅色主题仍带米白/浅蓝/浅绿底；正文字号硬编码散在 `theme.rs::section_style`、`markdown/plain.rs`（列表/引用）、`markdown/blocks.rs`（intro/callout/steps）、`illustrate.rs`（concept-card）四处，没有单一基准；渲染层为防注入一律转义原生 HTML，但写稿时不知道这条约束。

**修复：** ① 浅色主题 `section_bg` 一律 `#ffffff`（22 个；9 个白字深色主题保留深底），补 `light_themes_sit_on_pure_white_and_dark_themes_keep_their_dark_bg` 双向钉住两部分名单；② 正文字阶统一 16px / 行高 1.85 / 字距 0.02em：根 section、列表、checklist、引用、callout 正文、intro 框、steps、concept-card 全部对齐，intro 内边距 24→20px；③ blueprint 行内代码改浅蓝底深蓝字（`#dbeafe` / `#1e3a8a`）；④ 文章里 `<sub>` 改 Markdown 斜体。

**防复发：** ① 正文底色只允许「纯白」或「深色」两档，不留中间调——微信里 section 底色满屏铺开，任何浅灰/浅蓝/米白都会变成色带（与 2026-11-26 mist、2026-12-21 paper-red 同一条）；② 新增正文块一律沿用 16px 基准，不要另起 13/14/15px；③ 文内不写原生 HTML 标签，渲染层按约定转义。

**证据：** 重渲染 `ready/factseal-intro.html`：根 section `background:#ffffff`；字号只剩 16px（正文/列表/callout/intro）、21px（h2）、14px（行内代码）、13px（标签）；`letter-spacing` 只剩 `0.02em` 与两个标签的 `0.12em`；`&lt;sub&gt;` 0 处；375px CDP 模拟截图白底、无横向溢出、无 14/15px 碎字号。`cargo nextest run --all-features` 3351 passed / 2 skipped；fmt、clippy `-D warnings`、check-clean、check-invariants(89)、check-gates(14) 全绿。

## 相关记录

- `AGENTS.md`：开发时必须遵守的当前约束和模块边界。
- `CLAUDE.md`：较早期的详细排障笔记，保留作背景资料；新结论以本文为准。
- `PROGRESS.md`：按时间记录已完成的功能、验证和发布事实。
- `docs/WECHAT_REGRESSION_CHECKLIST_ZH.md`：微信真实回归执行清单，不替代根因记录。
