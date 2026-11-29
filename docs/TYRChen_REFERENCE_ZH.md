# tyrchen 项目学习借鉴清单

这份文档记录 MoonPub 对 [tyrchen](https://github.com/tyrchen) 多个项目的调研结论。
它回答三件事：他做得好的到底是什么、MoonPub 哪些已经具备、哪些是真差距且已移植。

调研日期：2026-11-29。仓库清单通过 GitHub API 拉取（60+ 仓库），逐个读 README、
核心源码与工程配置，不靠印象。

## 他厉害在哪

tyrchen 的仓库横跨 Rust SDK、CLI、编译器前端（tfparser）、monorepo 控制面
（repoctl）、macOS microVM（squib）和 AI Agent SDK（claude-agent-sdk-rs，79 stars）。
跟 MoonPub 直接相关的是两个微信公众号项目：

- [`wechat-pub-rs`](https://github.com/tyrchen/wechat-pub-rs)（18 stars）：微信 SDK。
  核心是 `specs/` 编号规格驱动、`traits.rs` 全接口抽象、按错误可重试性分类、
  HTTP 指数退避、BLAKE3 图片去重。
- [`wx-uploader`](https://github.com/tyrchen/wx-uploader)（24 stars）：微信 CLI。
  核心是 `state.rs` 的 OS 文件锁 + 原子保存 + fingerprint 去重，
  以及多模型 AI 封面（Gemini Nano Banana / OpenAI 可切）。

但真正值得学的不是功能清单，是**两层工程纪律**：

1. 先写规格再写代码（`specs/0001-rust-sdk.md` 把目标、范围、API、不包含项写清楚）。
2. 失败路径当成一等公民：错误带 `is_retryable()`，网络和存储都有锁/退避/原子性。

## 对照结论

| tyrchen 的做法 | MoonPub 现状 | 判断 |
|---|---|---|
| `specs/` 编号规格驱动 | 有 `docs/EXECUTION_PLAN_ZH.md`，但没有编号规格体系 | 流程可借鉴，非代码 |
| `traits.rs` 全接口抽象（TokenProvider / ContentUploader 等） | 已有 StepIo / WizardIo / ConfigureAction 等接缝四连 | **已具备，不重复做** |
| 错误按 `is_retryable()` 分类 + 指数退避 | 原为单次调用，临时错误直接失败 | **真差距，已移植** |
| BLAKE3 内容哈希图片去重 | 原按 `src` 字符串去重，路径写法不同就重传 | **真差距，已移植** |
| `state.rs` OS 文件锁 + 原子保存 | 原 `status.jsonl` 裸 append，并发会交错 | **真差距，已移植** |
| 草稿按 fingerprint 去重 / 更新 | `.media_id` 文件 + 删旧草稿已覆盖 | 已具备 |
| 多模型 AI 封面（Gemini / OpenAI） | 已支持 OpenAi / DeepSeek 的 `ai-art` | 可加 Gemini，非优先 |
| pre-commit / deny.toml / typos / git-cliff | 全部已有 | **早就学过一轮** |

## 本轮已移植

### 1. 微信 API 错误分类 + 有界重试（`src/wechat.rs`）

tyrchen 的 `is_retryable()` 给了直接的启发。MoonPub 用同步 ureq（不是 async），
所以不引入 runtime，在 `WechatClient` 内部做 `call_with_retry`：

- 错误按 errcode 分三类：`Backoff`（限流 45009/45011/45007、系统繁忙 -1、
  网络失败）、`RefreshToken`（40001/40014/42001/42007）、`Never`（IP 白名单
  40164、无效 media_id 40007 等配置/数据错误）。
- 指数退避 `base * 2^n`，饱和到 `max_delay_ms`；默认 3 次、300ms/3s。
- token 失效自动刷新一次并重放——对应 tyrchen 的 TokenProvider 核心价值，
  但不改 `create_draft(&self, token, ...)` 这类对外签名。
- `sleep` 是函数指针注入点：测试用 no-op，生产用 `std::thread::sleep`。

**刻意不移植**：tyrchen 把 `TokenProvider` / `ContentUploader` 全做成 trait。
MoonPub 已有接缝四连，且 CLI 是单进程单 client，再抽象一层只会增加测试样板。

### 2. 状态文件锁 + 并发安全（`src/status.rs`）

参考 `wx-uploader/src/state.rs` 的 OS 锁思路，但按 MoonPub 的日志语义调整：

- 锁挂在独立的 `status.jsonl.lock`（常驻同一 inode），不锁数据文件本身——
  读者 `status` / `check` 不拿锁，不会被写者阻塞。
- 用阻塞 `lock_exclusive()` 而非 `try_lock()`：手动 push 和定时 push 撞车是
  正常场景，后到的排队即可，不该直接失败。
- 写用 `O_APPEND + write_all` 整行落盘；读侧跳过不以 `}` 结尾的半行。
  **不用 temp + rename**：那是覆写型状态文件（tyrchen 的 state.json）的做法，
  JSONL 是追加日志，且 Windows 不能 rename 覆盖已存在文件。
- 锁用 `fs2`（MIT/Apache-2.0，MSRV 兼容 1.88）；std 的 `File::lock` 要 1.89。

### 3. 图片按内容去重（`src/image_dedup.rs`）

参考 BLAKE3 去重，但作用域收窄到**单次推送内**：

- key 是原始字节的 BLAKE3 hex，不是路径——`a.png` 和 `./assets/a.png`
  内容相同就只传一次（旧的按 `src` 字符串去重做不到）。
- 哈希**原始文件字节**，不哈希 `prepare_image` 的临时输出（后者每次路径不同）。
- 两条上传路径（API 与 cookie）共用同一个 `UploadDedup`。
- 失败不缓存：临时错误重试后仍可再上传。

**刻意不移植**：跨推送持久化 hash→URL 表。微信 CDN URL 的有效期与素材删除
不可控，陈旧缓存会让文章图裂；一次推送内的去重已覆盖真实痛点。

## 不应吸收

- 不把 MoonPub 变成通用微信 SDK。MoonPub 是「本地 Markdown → 可审查草稿」
  的 CLI，wechat-pub-rs 是给开发者 embed 的库，产品形态不同。
- 不复制 async/tokio + reqwest 栈。MoonPub 已用 ureq + 局部 tokio（浏览器 CDP），
  整体改 async 是高风险重构，收益只有并发上传——而这已被单次推送去重部分抵消。
- 不接 Gemini 文生图直到有真实需求。当前 `ai-art` 只支持 OpenAi（deepseek 无
  文生图能力），加模型是有成本的，不是"多一个选项"这么简单。
- 不复制 repoctl / squib 等与公众号发布无关的项目形态。

## 验证证据

2026-11-29 落地：`cargo nextest run --all-features` 1146 passed，
`./scripts/coverage.sh` 行覆盖 85.17%（门禁 78%），
`cargo clippy --all-targets --all-features --tests --benches -- -D warnings` 干净。
clippy 在本轮抓到两处真实问题（锁文件 `create` 未声明 `truncate(false)`、
`unlock()` 撞到 std 1.89 API 破坏 MSRV），都已修，见 ENGINEERING_LESSONS_ZH。
