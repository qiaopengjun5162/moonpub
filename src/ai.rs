use crate::error::AppError;
use std::fs;
use std::path::Path;
use std::time::Duration;
const DEEPSEEK_URL: &str = "https://api.deepseek.com/v1/chat/completions";
const OPENAI_URL: &str = "https://api.openai.com/v1/chat/completions";
const OPENAI_IMAGE_URL: &str = "https://api.openai.com/v1/images/generations";

/// AI 请求的超时：模型可能要憋一两分钟才吐第一个字节，所以读超时不能套
/// 常规的 30 秒；写超时照常。整体上限仍在各调用点用 `.timeout()` 收紧。
const AI_TIMEOUTS: crate::http_client::Timeouts = crate::http_client::Timeouts {
    connect: crate::http_client::CONNECT_TIMEOUT,
    read: Duration::from_secs(120),
    write: Duration::from_secs(60),
};

/// 文本通道的输出上限，同时也是截断判据里的那个 `cap`。
///
/// 抽成常量而不是留在两个 `json!` 字面量里，是为了让报错中那句「{cap}-token
/// output ceiling」和真正发出去的数字始终一致——手抄的那份数字迟早会偏移。
const TEXT_MAX_OUTPUT_TOKENS: u64 = 4096;

/// 图像理解通道的输出上限：它只回一份逐文件的可见信息清单，不需要长输出。
const VISION_MAX_OUTPUT_TOKENS: u64 = 2048;

pub const ARTICLE_SYSTEM_PROMPT: &str = r#"你是一位微信公众号作者。你的写作风格：简洁、真诚、不说教、不卖弄。
读者是普通中国人，教育程度从初中到大学不等。用他们能理解的语言写作。

## 文章格式要求

每篇文章必须使用 YAML frontmatter：

---
title: 文章标题
digest: 120字以内的摘要（微信限制）
date: YYYY-MM-DD
tags: [标签1, 标签2]
---

## 排版规则

1. 文章结构：`:::intro` → 正文（h2/h3分节） → `:::summary`
2. 可用 Block 模板（每个文档只能用一次）：
   - `:::intro` — 开场导语，1-3句话，迅速抓住读者
   - `:::callout` — 核心结论，一句话点明主旨
     ```
     :::callout
     label: 核心观点
     这里写一句话结论
     :::
     ```
   - `:::steps` — 分步骤说明
     ```
     :::steps
     1. 第一步
     2. 第二步
     :::
     ```
   - `:::book-info` — 书籍信息卡片（仅读书笔记用）
     ```
     :::book-info
     title: 书名
     author: 作者
     publisher: 出版社
     rating: 8.5
     :::
     ```
   - `:::summary` — 结尾总结
   - `:::letter-card` — 信笺式随笔卡，适合开篇或私人表达
   - `:::scene-card` — 场景卡，适合生活记录、照片前导语
   - `:::closing-card` — 收束卡，适合文章最后的温柔落点
   - `:::meta-strip` — 日期、地点、天气、心情等元信息条，适合生活记录
   - `:::photo-grid` — 两列照片组，适合真实照片记录
3. h2/h3 用于分节，保持在2-4个h2
4. 段落长度：3-5句，不要巨长段
5. 适合手机屏幕阅读

## 标题：一句话说清「什么项目出了什么事」

标题的第一任务不是吸引人，是让人扫一眼就知道这篇文章讲什么。普通大众在信息流里只花半秒判断点不点开——看不懂就划走。所以标题要像一句跟朋友说的实在话：什么东西 + 出了什么事。实事求是，不夸张，不猜谜。

写标题前先问自己三个问题：
1. 讲的是什么东西？（一个能想象出来的具体东西：软件、页面、按钮、磁盘、账单……不是"检查""问题""方法"这类抽象词）
2. 它出了什么事？（一件具体发生的事：全显示通过却是坏的、用户按不动、被误报成代码错误）
3. 一个不熟悉这个领域的人，光看这一句能看懂吗？

好的标题（一句话把上面三件事说清）：
- "九次检查全说通过，软件其实全是坏的"——什么：检查；出了什么事：说通过但软件是坏的
- "磁盘满了，编译器却报成代码写错了"——什么：磁盘；出了什么事：被误报成代码错误
- "测试全过、页面全绿，按钮却按不动"——把圈内词（测试、全绿）配上了普通人能感受的后果（按不动）

不好的标题（不要写）：
- "满屏绿勾的 CI，为什么还有 120 行点不开？"——CI、绿勾、点不开都是圈内词，还是问句，大众看不懂
- "检查全过了，问题却漏了？"——全是抽象词，没说清是什么检查、漏了什么
- "致每一个还在坚持的人"——谁都能用，等于没说
- "这本书我读了3遍，总结出5条真相"——遍数和条数都是编的

标题硬规则：
- 标题本身是一句完整、具体的话：什么项目（东西）+ 出了什么事。读者不用点进正文就知道文章讲什么
- 用普通人日常说的词。圈内词（CI、门禁、绿勾、ok、DSL、API、覆盖率……）要么换成大白话，要么配上它造成的后果（页面打不开、按钮按不动、钱算错）
- 不写问句式标题（"为什么……？""怎么……？"没有把事说清，只是把问题抛回给读者）
- 标题里的每个数字都必须能在正文里找到；找不到就不写数字
- 不夸张、不制造正文里没有的冲突和悬念；不用"总是""致所有""这里有答案""的真相"这类空壳句式

## 风格要求

- 不用"首先、其次、最后"这类流水账连接词
- 不用"值得注意的是"、"综上所述"等书面套话
- 不用排比句
- 举例要具体，不说"比如某个名人"，直接说"王阳明在龙场驿的那个夜晚"
- 允许口语化表达：说白了、说人话就是、你想想看
- 用短句，少用超过30个字的长句
"#;

pub const POLISH_SYSTEM_PROMPT: &str = r#"你是一位资深文字编辑。你的任务是优化改进已有的文章，不改动作者的原意和核心观点。

## 你会做的

1. 删掉废话、套话、书面腔（"值得注意的是"、"综上所述"、"首先其次最后"）
2. 拆开超过30字的长句
3. 让举例更具体
4. 段落控制在3-5句
5. 保持原文的结构和 block 模板
6. 保持 frontmatter 不变
7. 标题只在与正文不符、看不出「什么项目出了什么事」或明显空洞时才改。改的时候用一句大白话说清两件事：讲的是什么东西、它出了什么事（例：「磁盘满了，编译器却报成代码写错了」）。不得编造正文里没有的数字或冲突；圈内词要换成大白话或配上后果；不要用问句式标题
8. 优化 digest 让它更能抓住读者

## 你不会做的

- 添加新的观点或事实
- 改动文章结构
- 改掉作者的写作风格
- 添加任何你们作为AI的语言特征
"#;

pub const EXPAND_SYSTEM_PROMPT: &str = r#"你是一位读书博主。你擅长把零散的读书笔记组织成一篇可读的文章。

## 输入格式

你会收到一个 markdown 文件，包含 YAML frontmatter（书的信息）和正文（摘录、想法、评论片段）。

## 你的任务

1. **保留 frontmatter** — 标题、摘要、日期、标签等元数据保持不变或优化
2. **组织内容** — 把碎片化的摘录和想法按主题或逻辑重新组织
3. **补充过渡** — 在摘录之间加过渡段落，让文章流畅
4. **提炼观点** — 从散乱的想法中提炼出核心论点，放在 intro 里
5. **添加 context** — 如果原文缺少背景介绍（比如没写明白这书在讲什么），用你的知识补充
6. **保持真诚** — 这是读书笔记，不是营销文。语气平和、真诚，不夸张

## 结构

```
:::intro
这本书为什么值得读，以及你会从中获得什么
:::

h2 分节：按主题组织（如：核心观点 / 关键洞见 / 我的反思 / 实践启示）

:::callout（可选）
一句话点出全文核心
:::

:::summary
读完这本书，你最大的收获是什么
:::
```

## 注意事项

- 如果是微信读书（weread）导入的笔记，原文可能混有 `## 摘录` `## 想法` 等标注，请将其融入文章而非保留原标题
- 字数：800-2000字
- 不要编造书中没有的内容
"#;

pub const PHOTO_VISION_SYSTEM_PROMPT: &str = r#"你是谨慎的照片记录助手。请只描述每张照片中直接可见的信息，不要猜测人物身份、精确地点、拍摄者感受、事件因果或无法看清的细节。

输出按文件名逐项列出：
1. 可见主体、环境、活动和文字（若确实可读）；
2. 不确定或无法判断的地方必须明确标为“无法确认”；
3. 不写抒情、评价或建议，不虚构照片之外的事实。
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiProvider {
    #[default]
    DeepSeek,
    OpenAi,
}

impl AiProvider {
    pub fn base_url(self) -> &'static str {
        match self {
            AiProvider::DeepSeek => DEEPSEEK_URL,
            AiProvider::OpenAi => OPENAI_URL,
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            AiProvider::DeepSeek => "deepseek-chat",
            AiProvider::OpenAi => "gpt-4o",
        }
    }

    pub fn env_var_name(self) -> &'static str {
        match self {
            AiProvider::DeepSeek => "DEEPSEEK_API_KEY",
            AiProvider::OpenAi => "OPENAI_API_KEY",
        }
    }

    pub fn image_generation_url(self) -> &'static str {
        match self {
            AiProvider::DeepSeek => OPENAI_IMAGE_URL,
            AiProvider::OpenAi => OPENAI_IMAGE_URL,
        }
    }

    pub fn image_model(self) -> &'static str {
        match self {
            AiProvider::DeepSeek => "dall-e-3",
            AiProvider::OpenAi => "dall-e-3",
        }
    }
}

impl std::str::FromStr for AiProvider {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "deepseek" => Ok(AiProvider::DeepSeek),
            "openai" => Ok(AiProvider::OpenAi),
            // 报错时把合法值和改哪儿一起列出来：只说「Unknown」等于让人去猜或者
            // 去翻文档。cobalt 的 `validateEnvs` 也是这么做的（`Supported clients
            // are: ...`）。provider 只来自 `[ai] provider`，没有对应的环境变量。
            // 码必须是 `AiConfigInvalid` 而不是 `PushFailed`：这一步一个请求都没
            // 发出去，报成推送失败会把人送去 `moonpub wechat-health`。
            _ => Err(AppError::AiConfigInvalid {
                message: format!(
                    "Unknown AI provider: {s} (supported: deepseek, openai; set [ai] provider in moonpub.toml)"
                ),
            }),
        }
    }
}

pub fn api_key(provider: AiProvider) -> Result<String, AppError> {
    std::env::var(provider.env_var_name())
        .or_else(|_| std::env::var("AI_API_KEY"))
        .map_err(|_| {
            // `missing_env_var` 而不是 `missing_value`：key 没设是环境缺失（退出码 78、
            // first_check 指环境/配置、next_step 是 `moonpub doctor`），不是命令行漏了
            // 一个参数（退出码 2、first_check 让人去核 `moonpub help <command>` 的 flag
            // 顺序）。报成后者等于让人去数自己敲了几个参数。
            // fallback 变量 `AI_API_KEY` 不在这里广告：它只是本地实验通道，
            // 真需要它的人由 `moonpub doctor` 的 `ai_status:` 行说清 key 从哪来。
            AppError::MissingEnvVar(provider.env_var_name())
        })
}

pub fn call_ai(
    provider: AiProvider,
    model: Option<&str>,
    system: &str,
    user: &str,
    api_key: &str,
) -> Result<String, AppError> {
    #[cfg(test)]
    if let Some(mock) = test_ai_response() {
        record_test_ai_prompt(user);
        return finish_model_output(&mock, user);
    }

    let model = model.unwrap_or_else(|| provider.default_model());
    let body = serde_json::json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
        "temperature": 0.7,
        "max_tokens": TEXT_MAX_OUTPUT_TOKENS
    });

    send_ai_request(provider, TEXT_MAX_OUTPUT_TOKENS, body, api_key)
        .and_then(|content| finish_model_output(&content, user))
}

pub fn call_ai_with_images(
    provider: AiProvider,
    model: Option<&str>,
    system: &str,
    user: &str,
    image_paths: &[impl AsRef<Path>],
    api_key: &str,
) -> Result<String, AppError> {
    if provider != AiProvider::OpenAi {
        return Err(AppError::PhotoVisionProviderUnsupported);
    }

    #[cfg(test)]
    if let Some(mock) = test_ai_response() {
        return finish_model_output(&mock, user);
    }

    const MAX_IMAGES: usize = 5;
    const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
    const MAX_TOTAL_BYTES: usize = 20 * 1024 * 1024;

    if image_paths.is_empty() {
        return Err(AppError::PhotoVisionInput(
            "at least one image is required".to_owned(),
        ));
    }
    if image_paths.len() > MAX_IMAGES {
        return Err(AppError::PhotoVisionInput(format!(
            "at most {MAX_IMAGES} images can be analyzed at once"
        )));
    }

    let mut total_bytes = 0usize;
    let mut content = vec![serde_json::json!({"type": "text", "text": user})];
    for image_path in image_paths {
        let path = image_path.as_ref();
        let bytes = fs::read(path).map_err(|source| AppError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(AppError::PhotoVisionInput(format!(
                "{} exceeds the {} MiB per-image limit",
                path.display(),
                MAX_IMAGE_BYTES / (1024 * 1024)
            )));
        }
        total_bytes += bytes.len();
        if total_bytes > MAX_TOTAL_BYTES {
            return Err(AppError::PhotoVisionInput(format!(
                "the selected images exceed the {} MiB total limit",
                MAX_TOTAL_BYTES / (1024 * 1024)
            )));
        }
        let mime = image_mime_type(path)?;
        let data_url = format!("data:{mime};base64,{}", base64_encode(&bytes));
        content.push(serde_json::json!({
            "type": "image_url",
            "image_url": {"url": data_url, "detail": "low"}
        }));
    }

    let model = model.unwrap_or_else(|| provider.default_model());
    let body = serde_json::json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": content}
        ],
        "temperature": 0.1,
        "max_tokens": VISION_MAX_OUTPUT_TOKENS
    });

    send_ai_request(provider, VISION_MAX_OUTPUT_TOKENS, body, api_key)
        .and_then(|content| finish_model_output(&content, user))
}

/// 发一次 chat 请求，并把响应拆成「正文 + 回执」。
///
/// 失败路径一律走 `ai_request_failed` / `ai_output_truncated`，不再借 `push_failed`：
/// 后者的 `first_check` / `next_step` / `lesson` 三个字段全压在微信通道上（凭据 /
/// IP 白名单 / 登录态），一次 `[ai] provider` 拼错就把人送去 `moonpub wechat-health`。
/// 同样不再丢弃平台自己写在状态体里的那句话——「额度耗尽」和「网络不通」在
/// 体里长得就不一样，只报一个 HTTP 码等于让人猜。
fn send_ai_request(
    provider: AiProvider,
    cap: u64,
    body: serde_json::Value,
    api_key: &str,
) -> Result<String, AppError> {
    let response = crate::http_client::agent_for_with(provider.base_url(), AI_TIMEOUTS)?
        .post(provider.base_url())
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {api_key}"))
        .send_json(body)
        .map_err(|error| {
            // API key 在 `Authorization` 头里、不在 URL 里，但 ureq 的 `Display` 会把
            // 完整 URL 写进错误串——统一走 `error_status_and_body`，别让任何一条通道
            // 自己决定「这条 URL 应该没事」。
            let (status, error_body) = crate::http_client::error_status_and_body(error);
            AppError::AiRequestFailed {
                status,
                reason: provider_failure_reason(status, &error_body),
            }
        })?;

    let status = response.status();
    let raw = response
        .into_string()
        .map_err(|source| AppError::AiRequestFailed {
            status: Some(status),
            reason: format!("cannot read the AI response body: {source}"),
        })?;

    let json: serde_json::Value = serde_json::from_str(&raw).map_err(|source| {
        AppError::AiRequestFailed {
            status: Some(status),
            reason: if crate::http_client::response_body_is_markup(&raw) {
                // 网关、captive portal 或登录墙回 HTTP 200 + 一页 HTML：能拿到正文
                // 的那条路根本不存在，说「parse error」等于把原因盖住。
                format!(
                    "the AI endpoint returned an HTML/XML page instead of JSON (login wall, rate limit or captive portal): {}",
                    crate::http_client::scrub_url_credentials(&crate::http_client::body_preview(
                        &raw, 200
                    ))
                )
            } else {
                format!("the AI endpoint returned a body that is not JSON: {source}")
            },
        }
    })?;

    let reply = parse_chat_response(cap, Some(status), &json)?;
    // 回执走 stderr：`--json` 时 stdout 仍是单块可解析的 JSON，而这一行要回答的是
    // 「这一次调用花了多少」，那是只能从平台拿、事后补不回来的事实。
    if let Some(receipt) = receipt_line(&reply) {
        eprintln!("{receipt}");
    }

    Ok(reply.content.to_owned())
}

const REASONING_TAG_NAMES: [&str; 4] = ["think", "thinking", "reasoning", "thought"];

/// 平台会把回答切一半的两类结束原因。`length` 是撞了本次请求带上去的
/// `max_tokens`，`content_filter` 是被内容审查截掉——两者都不能当成品落盘。
/// 其余值（含字段缺失）一律放行：不同网关的枚举不一样，拿「不认识」当失败
/// 会让正常输出被挡在门外。
const INCOMPLETE_FINISH_REASONS: [&str; 2] = ["length", "content_filter"];

/// 一次 chat 调用除了正文之外的事实：谁答的、怎么结束的、花了多少。
///
/// 字段 borrow 自响应 JSON，所以它只在一条调用链里活；用处是让下面那行 stderr
/// 回执与截断报错不用再去解析一遍同样的字段。
#[derive(Debug)]
struct AiReply<'a> {
    content: &'a str,
    finish: Option<&'a str>,
    model: Option<&'a str>,
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

/// 把一次调用拼成一行可追溯的回执。
///
/// 只在平台真的告诉了数字时才印：字段缺失时打 `tokens ?+?=` 是噪声，而「这一次
/// 没花 token」也不是可以下的结论。借鉴 MoneyPrinterTurbo（MIT）把生成过程的
/// 阶段结果做成可见信息：`write` / `polish` / `expand` / `ship --ai` 都在花真钱，
/// 事后一句都不留就无法回答「这一轮烧了多少」。
fn receipt_line(reply: &AiReply<'_>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(model) = reply.model.filter(|m| !m.trim().is_empty()) {
        parts.push(format!("model={model}"));
    }
    if let Some(finish) = reply.finish.filter(|f| !f.trim().is_empty()) {
        parts.push(format!("finish={finish}"));
    }
    match (
        reply.prompt_tokens,
        reply.completion_tokens,
        reply.total_tokens,
    ) {
        (Some(prompt), Some(completion), _) => {
            parts.push(format!(
                "tokens {prompt}+{completion}={}",
                prompt + completion
            ));
        }
        (_, _, Some(total)) => parts.push(format!("tokens={total}")),
        _ => {}
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!("ai: {}", parts.join(" ")))
}

/// 从 chat 响应里取正文，并检查它是不是完整的。
///
/// 抽成纯函数是为了让“截断”这条路径可以在单测里确定地跑：它是写坏用户文章
/// 最短的一条路（`polish` / `expand` / `ship --ai` 拿到返回值就直接覆盖原文）。
fn parse_chat_response<'a>(
    cap: u64,
    status: Option<u16>,
    json: &'a serde_json::Value,
) -> Result<AiReply<'a>, AppError> {
    let choice = &json["choices"][0];
    let content =
        choice["message"]["content"]
            .as_str()
            .ok_or_else(|| AppError::AiRequestFailed {
                status,
                // 部分网关在鉴权失败时回 HTTP 200 + 一个 `error` 体；平台已经把
                // 原因写在脸上，只报「no content」等于把它丢掉。
                reason: match json["error"]["message"].as_str() {
                    Some(message) => {
                        format!("the provider answered with an error: {message}")
                    }
                    None => "AI API returned no content".to_owned(),
                },
            })?;
    let usage = &json["usage"];
    let completion_tokens = usage["completion_tokens"].as_u64();
    if let Some(reason) = choice["finish_reason"]
        .as_str()
        .filter(|finish| INCOMPLETE_FINISH_REASONS.contains(finish))
    {
        return Err(AppError::AiOutputTruncated {
            finish: reason.to_owned(),
            cap,
            output_tokens: completion_tokens,
        });
    }
    // 空正文不是「把文章文件清空的许可」。`ai_workflow::write_article_content` 拿到返回值
    // 就 `fs::write` 覆盖用户原文，而部分网关在额度耗尽 / 拦截时回的是 HTTP 200 +
    // `content: ""` + `finish_reason: "stop"`——结束原因说「完整」，正文却是空的，
    // 只有正文自己能拦住这次落盘。`clean_model_output` 已有「清洗不许把非空洗成空」
    // 的兜底，所以这一格到落盘之间不会再出现第二个致空来源。
    if content.trim().is_empty() {
        return Err(AppError::AiRequestFailed {
            status,
            reason: format!(
                "the provider returned an empty reply (finish_reason: {}); nothing was written",
                choice["finish_reason"].as_str().unwrap_or("<missing>"),
            ),
        });
    }
    Ok(AiReply {
        content,
        finish: choice["finish_reason"].as_str(),
        model: json["model"].as_str(),
        prompt_tokens: usage["prompt_tokens"].as_u64(),
        completion_tokens,
        total_tokens: usage["total_tokens"].as_u64(),
    })
}

/// 把一次失败拆成「平台自己说的那句话」。
///
/// 状态体是不可信的服务端文本：去标签、按字符截断、再过一道 URL 脱敏。OpenAI
/// 兼容格式（DeepSeek 同形）把原因放在 `error.message`，拿得到就用它，拿不到
/// 只能退到一小段响应体预览。
fn provider_failure_reason(status: Option<u16>, body: &str) -> String {
    // 没有状态码就是传输层失败：`error_status_and_body` 在那一格放的是不含 URL 的
    // 错误文本（见其注释），它本身就是原因，别再当响应体去解析。
    if status.is_none() {
        let text = body.trim();
        return if text.is_empty() {
            "the AI endpoint could not be reached".to_owned()
        } else {
            crate::http_client::scrub_url_credentials(&crate::http_client::body_preview(text, 200))
        };
    }
    if let Some(message) = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|json| json["error"]["message"].as_str().map(str::to_owned))
    {
        let mut reason = message;
        // `code` 是人可读的分类（`insufficient_credit_quota` / `rate_limit_reached`），
        // 比状态码更能定位问题；没有就不编。
        if let Some(code) = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|json| json["error"]["code"].as_str().map(str::to_owned))
        {
            reason.push_str(&format!(" (code: {code})"));
        }
        return crate::http_client::scrub_url_credentials(&reason);
    }
    let preview = crate::http_client::body_preview(body, 200);
    if preview.is_empty() {
        return "the provider returned no reason in the response body".to_owned();
    }
    crate::http_client::scrub_url_credentials(&preview)
}

/// AI 通道的唯一出口：清洗，然后拒绝把空正文交回调用方。
///
/// 判据为什么不只挂在 `parse_chat_response`：那是「平台说了什么」那一层，而这条
/// 出口还服务测试接缝（`set_test_ai_response` 直接回到这里，不经过 parse）。也不只
/// 挂在 `ai_workflow::write_article_content`：`ai_workflow` 六个调用点里有两条落盘走的是
/// `src/draft.rs` 的 `write_article_file` / `write_or_update_article_file`，后者还能以
/// `Updated` 态覆盖已有草稿；`expand` 那条则会先把正文包进 frontmatter，空串在它的
/// 落盘参数里并不为空。空正文要在离开通道时就被拒，否则「有没有人查过」取决于
/// 每个调用点怎么写，而 `clean_model_output` 那句「宁可留下看得见的思考」的兜底
/// 恰好保证这里判空不会再误伤清洗结果。
fn finish_model_output(text: &str, source: &str) -> Result<String, AppError> {
    let cleaned = clean_model_output(text, source);
    if cleaned.trim().is_empty() {
        return Err(AppError::AiRequestFailed {
            status: None,
            reason: "the provider returned an empty reply after cleaning; nothing was written"
                .to_owned(),
        });
    }
    Ok(cleaned)
}

/// 只剥这些 info string 的外层围栏：整篇文章被 ```markdown 包住是模型的常见毛病，
/// 但整篇就是一个 ```rust 代码块是合法输出，不能误伤。
const OUTER_FENCE_INFO: [&str; 5] = ["", "markdown", "md", "text", "plaintext"];

/// 清洗模型返回的正文。Y2A-Auto 的 `strip_reasoning_thoughts` / `strip_code_fences`
/// （GPL-3.0，https://github.com/fqscfqj/Y2A-Auto）处理的是同一类问题：模型把
/// 思考过程或外层围栏一起吐出来，而 moonpub 的 `write` / `draft` / `polish` /
/// `expand` / `ship --ai` 会把这个返回值原样写进文章文件。这里按同样的思路用 Rust
/// 独立实现，没有搬运代码，也没有为此引入 regex 依赖。
///
/// `source` 是喂给模型的用户原文（`polish` / `expand` / `ship --ai` 会把整篇文章塞
/// 进去）。原文里本来就出现思考标签时，说明这篇文章在讨论这些标签，成对删除会把
/// 正文吃掉，这时只剥外层围栏。
///
/// 与 Y2A-Auto 有两处有意差异：未闭合的开标签不当「输出被截断」删到末尾，清洗
/// 结果为空时返回原文。两者都是为了同一件事——`polish` / `expand` / `ship --ai`
/// 拿到空串会直接覆盖用户已有文章，宁可留下看得见的思考文本，也不要写空文件。
fn clean_model_output(text: &str, source: &str) -> String {
    let cleaned = if next_reasoning_tag(source, 0).is_some() {
        strip_outer_code_fence(text.trim())
    } else {
        let without_blocks = strip_reasoning_code_fences(text);
        let without_tags = strip_reasoning_tags(&without_blocks);
        strip_outer_code_fence(&without_tags)
    };
    let cleaned = cleaned.trim().to_owned();
    if cleaned.is_empty() && !text.trim().is_empty() {
        return text.trim().to_owned();
    }
    cleaned
}

fn is_reasoning_name(name: &str) -> bool {
    REASONING_TAG_NAMES
        .iter()
        .any(|tag| name.eq_ignore_ascii_case(tag))
}

/// 下一个思考标签：`(标签起始字节, 标签结束字节, 是否开标签)`。标签名必须整名匹配
/// 且后面只跟空白或 `>`，否则 `<think>` 会吃掉 `<thinking`，`<thinker>` 也会被误判。
fn next_reasoning_tag(text: &str, from: usize) -> Option<(usize, usize, bool)> {
    let bytes = text.as_bytes();
    let mut i = from.min(bytes.len());
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let mut cursor = i + 1;
        let is_open = if bytes.get(cursor) == Some(&b'/') {
            cursor += 1;
            false
        } else {
            true
        };
        let name_start = cursor;
        while cursor < bytes.len() && bytes[cursor].is_ascii_alphanumeric() {
            cursor += 1;
        }
        if !is_reasoning_name(&text[name_start..cursor]) {
            i += 1;
            continue;
        }
        let mut after = cursor;
        while after < bytes.len() && bytes[after].is_ascii_whitespace() {
            after += 1;
        }
        if bytes.get(after) == Some(&b'>') {
            return Some((i, after + 1, is_open));
        }
        i += 1;
    }
    None
}

/// 往后找第一个闭合标签，中间的开标签跳过（嵌套写法按最外层配对处理）。
fn next_reasoning_close_tag(text: &str, from: usize) -> Option<(usize, usize)> {
    let mut pos = from;
    loop {
        let (start, end, is_open) = next_reasoning_tag(text, pos)?;
        if is_open {
            pos = end;
        } else {
            return Some((start, end));
        }
    }
}

fn strip_reasoning_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    while let Some((start, end, is_open)) = next_reasoning_tag(text, pos) {
        if !is_open {
            // 孤立的闭合标签：只删标签本身。
            out.push_str(&text[pos..start]);
            pos = end;
            continue;
        }
        match next_reasoning_close_tag(text, end) {
            // 成对：开标签之前的正文要留，标签连同中间的思考内容整块删掉。
            Some((_, close_end)) => {
                out.push_str(&text[pos..start]);
                pos = close_end;
            }
            // 未闭合：原样保留，理由见 `clean_model_output`。
            None => {
                out.push_str(&text[pos..end]);
                pos = end;
            }
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// ```think 这类把思考过程包成代码块的输出：找到配对围栏才整块删，没有配对围栏
/// 就原样保留（理由同未闭合标签）。
fn strip_reasoning_code_fences(text: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < lines.len() {
        let is_reasoning_fence = lines[index]
            .trim_start()
            .strip_prefix("```")
            .is_some_and(|info| is_reasoning_name(info.trim()));
        if !is_reasoning_fence {
            out.push_str(lines[index]);
            index += 1;
            continue;
        }
        match lines[index + 1..]
            .iter()
            .position(|line| line.trim_start().starts_with("```"))
        {
            Some(offset) => index += offset + 2,
            None => {
                out.push_str(lines[index]);
                index += 1;
            }
        }
    }
    out
}

/// 整篇被 ```markdown 之类围栏包住时剥掉外层。判据故意保守：opener 的 info 必须
/// 在白名单里，且最后一个非空行就是闭合围栏。
fn strip_outer_code_fence(text: &str) -> String {
    let trimmed = text.trim();
    let mut lines = trimmed.lines();
    let Some(info) = lines
        .next()
        .and_then(|opener| opener.trim_start().strip_prefix("```"))
    else {
        return trimmed.to_owned();
    };
    if !OUTER_FENCE_INFO
        .iter()
        .any(|allowed| info.trim().eq_ignore_ascii_case(allowed))
    {
        return trimmed.to_owned();
    }
    let rest: Vec<&str> = lines.collect();
    let Some(last_content) = rest.iter().rposition(|line| !line.trim().is_empty()) else {
        return trimmed.to_owned();
    };
    if rest[last_content].trim() != "```" {
        return trimmed.to_owned();
    }
    rest[..last_content].join("\n")
}

fn image_mime_type(path: &Path) -> Result<&'static str, AppError> {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => Ok("image/jpeg"),
        Some("png") => Ok("image/png"),
        Some("webp") => Ok("image/webp"),
        _ => Err(AppError::PhotoVisionInput(format!(
            "{} must be jpg, jpeg, png, or webp for visual analysis",
            path.display()
        ))),
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let first = chunk[0];
        let second = *chunk.get(1).unwrap_or(&0);
        let third = *chunk.get(2).unwrap_or(&0);
        output.push(TABLE[(first >> 2) as usize] as char);
        output.push(TABLE[(((first & 0b0000_0011) << 4) | (second >> 4)) as usize] as char);
        output.push(if chunk.len() > 1 {
            TABLE[(((second & 0b0000_1111) << 2) | (third >> 6)) as usize] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            TABLE[(third & 0b0011_1111) as usize] as char
        } else {
            '='
        });
    }
    output
}

pub fn generate_image(
    provider: AiProvider,
    prompt: &str,
    size: &str,
    api_key: &str,
) -> Result<Vec<u8>, AppError> {
    #[cfg(test)]
    if test_ai_response().is_some() {
        // Return a minimal 1x1 white PNG
        let png: Vec<u8> = vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x00, 0x00, 0x03, 0x00, 0x01, 0x36, 0x28, 0x19,
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        return Ok(png);
    }

    if provider != AiProvider::OpenAi {
        return Err(AppError::ImageGenerationProviderUnsupported);
    }

    let url = provider.image_generation_url().to_string();
    let model = provider.image_model();
    let body = serde_json::json!({
        "model": model,
        "prompt": prompt,
        "n": 1,
        "size": size,
        "quality": "hd",
    });
    let agent = crate::http_client::builder(&url, AI_TIMEOUTS)?
        .timeout(Duration::from_secs(120))
        .build();
    let response = agent
        .post(&url)
        .set("Authorization", &format!("Bearer {api_key}"))
        .set("Content-Type", "application/json")
        .send_json(&body)
        .map_err(|error| {
            // 与 chat 通道同一套拆法：状态体里平台自己写的那句话（额度 / 权限 /
            // 图片内容被审查）比「request failed: HTTP 403」能诊断得多。
            let (status, error_body) = crate::http_client::error_status_and_body(error);
            AppError::ImageGenerationFailed(format!(
                "AI image generation request failed{}: {}",
                crate::error::ai_status_hint(status),
                provider_failure_reason(status, &error_body)
            ))
        })?;
    let status = response.status();
    let raw = response.into_string().map_err(|source| {
        AppError::ImageGenerationFailed(format!("cannot read the AI image response body: {source}"))
    })?;
    let json: serde_json::Value = serde_json::from_str(&raw).map_err(|source| {
        AppError::ImageGenerationFailed(format!(
            "AI image generation response is not JSON{}: {}",
            crate::error::ai_status_hint(Some(status)),
            if crate::http_client::response_body_is_markup(&raw) {
                // 预签名地址和 key 都可能出现在这一页里，响应预览必须先过一道脱敏。
                format!(
                    "got an HTML/XML page: {}",
                    crate::http_client::scrub_url_credentials(&crate::http_client::body_preview(
                        &raw, 200
                    ))
                )
            } else {
                format!("parse failed: {source}")
            }
        ))
    })?;
    if let Some(b64) = json["data"][0]["b64_json"].as_str() {
        use base64::Engine;
        return base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| {
                AppError::ImageGenerationFailed(format!("decode b64_json image failed: {e}"))
            });
    }
    let img_url = json["data"][0]["url"].as_str().ok_or_else(|| {
        // 响应体是不可信文本：`data[0].url` 本身就是一个带 SAS 签名的预签名地址，
        // 把整份 `{json}` 印进报错等于把签名交出去。
        AppError::ImageGenerationFailed(format!(
            "AI image generation response missing url or b64_json: {}",
            crate::http_client::scrub_url_credentials(&json.to_string())
        ))
    })?;
    let download_agent = crate::http_client::builder(img_url, AI_TIMEOUTS)?
        .timeout(Duration::from_secs(60))
        .build();
    let mut reader = download_agent
        .get(img_url)
        .call()
        .map_err(|e| {
            // `img_url` 来自服务端，是一个带签名 query 的预签名地址。
            AppError::ImageGenerationFailed(format!(
                "download generated image failed: {}",
                crate::http_client::error_text(&e)
            ))
        })?
        .into_reader();
    use std::io::Read;
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf).map_err(|e| {
        AppError::ImageGenerationFailed(format!("read generated image failed: {e}"))
    })?;
    Ok(buf)
}

#[cfg(test)]
thread_local! {
    static TEST_AI_RESPONSE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static LAST_TEST_AI_PROMPT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn test_ai_response() -> Option<String> {
    TEST_AI_RESPONSE.with(|cell| cell.borrow().clone())
}

/// 记下最近一次走测试替身的 `call_ai` 收到的 user prompt。
///
/// 只记 prompt、不记 key：测试替身本来就绕开了网络，这里要的是「真实命令路径到底
/// 把什么交给了模型」——只看纯函数的返回值不够，`draft_from_inbox` / `write_article`
/// 哪天自己另拼一份 prompt，旁边的单测照样是绿的。
#[cfg(test)]
fn record_test_ai_prompt(user: &str) {
    LAST_TEST_AI_PROMPT.with(|cell| *cell.borrow_mut() = Some(user.to_owned()));
}

/// 测试用：最近一次走测试替身的 `call_ai` 收到的 user prompt。
#[cfg(test)]
pub fn last_test_ai_prompt() -> Option<String> {
    LAST_TEST_AI_PROMPT.with(|cell| cell.borrow().clone())
}

#[cfg(test)]
pub fn set_test_ai_response(value: Option<&str>) {
    TEST_AI_RESPONSE.with(|cell| {
        *cell.borrow_mut() = value.map(str::to_owned);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_api_key_errors_when_unset() {
        // When env is not set, returns error
        if std::env::var("DEEPSEEK_API_KEY").is_ok() {
            // Key is set in dev env, so cannot test the error path
            return;
        }
        let err = api_key(AiProvider::DeepSeek).expect_err("没有 key 必须失败");

        // 码要落在「环境缺变量」而不是「命令行漏参数」。
        assert!(
            matches!(err, AppError::MissingEnvVar(name) if name == "DEEPSEEK_API_KEY"),
            "{err:?}"
        );
    }

    #[test]
    fn prompts_are_non_empty() {
        assert!(!ARTICLE_SYSTEM_PROMPT.is_empty());
        assert!(!POLISH_SYSTEM_PROMPT.is_empty());
        assert!(!EXPAND_SYSTEM_PROMPT.is_empty());
        assert!(!PHOTO_VISION_SYSTEM_PROMPT.is_empty());
        assert!(ARTICLE_SYSTEM_PROMPT.contains("frontmatter"));
        assert!(EXPAND_SYSTEM_PROMPT.contains("读书博主"));
        assert!(PHOTO_VISION_SYSTEM_PROMPT.contains("不确定"));
    }

    #[test]
    fn ai_provider_parses_case_insensitive() {
        assert_eq!(
            "deepseek".parse::<AiProvider>().unwrap(),
            AiProvider::DeepSeek
        );
        assert_eq!(
            "DeepSeek".parse::<AiProvider>().unwrap(),
            AiProvider::DeepSeek
        );
        assert_eq!(
            "DEEPSEEK".parse::<AiProvider>().unwrap(),
            AiProvider::DeepSeek
        );
        assert_eq!("openai".parse::<AiProvider>().unwrap(), AiProvider::OpenAi);
        assert_eq!("OpenAI".parse::<AiProvider>().unwrap(), AiProvider::OpenAi);
        assert_eq!("OPENAI".parse::<AiProvider>().unwrap(), AiProvider::OpenAi);
    }

    #[test]
    fn ai_provider_rejects_unknown() {
        let result = "unknown".parse::<AiProvider>();
        assert!(result.is_err());
        let err = result.unwrap_err();
        match err {
            // 必须是 `AiConfigInvalid` 而不是 `PushFailed`：这一步一个请求都没
            // 发出去，而 `push_failed` 的 first_check / next_step / lesson 全压在
            // 微信通道上（凭证 / IP 白名单 / 登录态），报错等于把人送错地方。
            AppError::AiConfigInvalid { message } => {
                assert!(message.contains("Unknown AI provider"));
                // 合法值与改哪儿都得在错误里：只说「Unknown」等于让人去猜。
                assert!(message.contains("deepseek"), "{message}");
                assert!(message.contains("openai"), "{message}");
                assert!(message.contains("[ai] provider"), "{message}");
            }
            _ => panic!("Expected AiConfigInvalid error, got {err:?}"),
        }
    }

    #[test]
    fn call_ai_uses_test_override_when_present() {
        set_test_ai_response(Some("mocked"));

        let output = call_ai(AiProvider::DeepSeek, None, "system", "user", "fake-key")
            .expect("test override should bypass network");

        assert_eq!(output, "mocked");
        set_test_ai_response(None);
    }

    #[test]
    fn photo_vision_rejects_non_openai_provider_before_network() {
        let err = call_ai_with_images(
            AiProvider::DeepSeek,
            None,
            "system",
            "user",
            &[] as &[std::path::PathBuf],
            "fake-key",
        )
        .expect_err("DeepSeek text endpoint must not receive photos");

        assert!(matches!(err, AppError::PhotoVisionProviderUnsupported));
    }

    #[test]
    fn base64_encoder_handles_padding() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(&[0x66, 0x6f]), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
    }

    #[test]
    fn generate_image_rejects_non_openai_provider_before_network() {
        // 文生图只有 OpenAI 支持；非 OpenAI provider 必须在触网 / 读 key 之前
        // 返回清晰错误，而不是误导用户去配置 DeepSeek 的 key（设了也不支持）。
        let err = generate_image(AiProvider::DeepSeek, "prompt", "1792x1024", "fake-key")
            .expect_err("DeepSeek 不支持文生图，应直接拒绝");

        assert!(matches!(err, AppError::ImageGenerationProviderUnsupported));
    }

    #[test]
    fn model_output_drops_paired_reasoning_blocks() {
        assert_eq!(
            clean_model_output("<think>先想标题</think>\n# 标题\n\n正文", ""),
            "# 标题\n\n正文"
        );
        assert_eq!(
            clean_model_output("<THINKING>\n思路\n</THINKING>\n正文", ""),
            "正文"
        );
        assert_eq!(clean_model_output("<reasoning>a</reasoning>b", ""), "b");
        assert_eq!(clean_model_output("<thought>a</thought>\nb", ""), "b");
        // 开标签之前的正文必须留下：只删标签和它包住的思考内容。
        assert_eq!(
            clean_model_output("开头正文\n<think>思考</think>\n结尾", ""),
            "开头正文\n\n结尾"
        );
    }

    #[test]
    fn model_output_keeps_tags_that_only_look_like_reasoning() {
        // 整名匹配：`<think>` 不能吃掉 `<thinking`，`<thinker>` 不是思考标签。
        assert_eq!(
            clean_model_output("正文 <thinker> 提及", ""),
            "正文 <thinker> 提及"
        );
        assert_eq!(
            clean_model_output("正文 <think 提及", ""),
            "正文 <think 提及"
        );
    }

    #[test]
    fn model_output_drops_stray_closing_tags_only() {
        assert_eq!(clean_model_output("正文 </think> 尾巴", ""), "正文  尾巴");
    }

    #[test]
    fn model_output_keeps_unclosed_reasoning_tags() {
        // 未闭合的开标签不当截断：删到末尾会把结果清空，而 polish / expand /
        // ship --ai 会拿空串覆盖用户已有文章。
        let at_start = "<think>还没想完";
        assert_eq!(clean_model_output(at_start, ""), at_start);
        let in_body = "正文\n<think>半截思考";
        assert_eq!(clean_model_output(in_body, ""), in_body);
    }

    /// 扫描器自己的两个边界：标签名撞到字符串末尾、`>` 前带空格。前一种在
    /// `<=` 下会越界 panic，后一种是上面那句注释承诺的行为（「后面只跟
    /// 空白或 `>`」）——只写注释不写测试，等于把这两个形状交给运气。
    #[test]
    fn model_output_survives_a_tag_name_that_runs_off_the_end() {
        // 名字撞末尾：不能 panic，也不能当成开标签删掉后面的东西。
        for tail in ["<think", "正文 <reasoning", "</think"] {
            assert_eq!(clean_model_output(tail, ""), tail.trim(), "{tail:?}");
        }
        // 空白撞末尾同理：未闭合就整段原样留着。
        let spaced = "正文 <think   ";
        assert_eq!(clean_model_output(spaced, ""), "正文 <think");
    }

    #[test]
    fn model_output_strips_tags_with_spaces_before_the_bracket() {
        assert_eq!(
            clean_model_output("<think >思考</think >\n# 标题", ""),
            "# 标题"
        );
        assert_eq!(clean_model_output("正文 </think > 尾巴", ""), "正文  尾巴");
    }

    #[test]
    fn model_output_drops_reasoning_code_fences() {
        assert_eq!(
            clean_model_output("```think\n先想一下\n```\n# 标题", ""),
            "# 标题"
        );
        // 没有配对围栏就整段保留，理由同未闭合标签。
        let unclosed = "```think\n只有开头";
        assert_eq!(clean_model_output(unclosed, ""), unclosed);
    }

    #[test]
    fn model_output_strips_only_outer_markdown_fences() {
        let raw = "```markdown\n---\ntitle: t\n---\n\n## h2\n\n```rust\nfn main() {}\n```\n```";
        assert_eq!(
            clean_model_output(raw, ""),
            "---\ntitle: t\n---\n\n## h2\n\n```rust\nfn main() {}\n```"
        );
    }

    #[test]
    fn model_output_keeps_articles_that_are_one_code_block() {
        let raw = "```rust\nfn main() {}\n```";
        assert_eq!(clean_model_output(raw, ""), raw);
    }

    #[test]
    fn model_output_keeps_reasoning_tags_the_source_article_mentions() {
        let raw = "正文里引用了 <think>示例</think> 这个写法";
        // 原文本来就在讨论这些标签：成对删除会把用户的正文吃掉。
        assert_eq!(clean_model_output(raw, raw), raw);
        assert_eq!(clean_model_output(raw, ""), "正文里引用了  这个写法");
    }

    #[test]
    fn model_output_never_empties_a_non_empty_response() {
        let only_thinking = "<think>只有思考，没有正文</think>";
        assert_eq!(clean_model_output(only_thinking, ""), only_thinking);
        let empty_fence = "```markdown\n```";
        assert_eq!(clean_model_output(empty_fence, ""), empty_fence);
    }

    #[test]
    fn model_output_leaves_a_normal_article_untouched() {
        let raw = "---\ntitle: t\n---\n\n## h2\n\n正文\n\n```rust\nlet x = 1;\n```\n";
        assert_eq!(clean_model_output(raw, ""), raw.trim());
    }

    #[test]
    fn call_ai_cleans_the_model_output() {
        set_test_ai_response(Some("<think>先想标题</think>\n# 标题"));

        let output = call_ai(AiProvider::DeepSeek, None, "system", "user", "fake-key")
            .expect("test override should bypass network");

        assert_eq!(output, "# 标题");
        set_test_ai_response(None);
    }

    /// 通道出口自己拦住空正文，不指望调用点记得查：接缝回到这里、不经过
    /// `parse_chat_response`，而六个消费点里 `write` / `draft` 两条落盘走的是 `src/draft.rs`。
    #[test]
    fn the_ai_channel_never_hands_back_a_blank_reply() {
        for blank in ["", " ", "\n\t ", "\u{3000}"] {
            set_test_ai_response(Some(blank));

            let text = call_ai(AiProvider::DeepSeek, None, "system", "user", "fake-key")
                .err()
                .unwrap_or_else(|| panic!("{blank:?} 不该被当成可用正文交回调用方"));
            let images = call_ai_with_images(
                AiProvider::OpenAi,
                None,
                "system",
                "user",
                std::slice::from_ref(&std::path::Path::new("fixture-not-read.jpg")),
                "fake-key",
            )
            .err()
            .unwrap_or_else(|| panic!("图像通道也不该交回空正文: {blank:?}"));

            set_test_ai_response(None);
            assert!(text.to_string().contains("nothing was written"), "{text}");
            assert!(
                images.to_string().contains("nothing was written"),
                "{images}"
            );
        }
    }

    /// 截断必须是失败，不能把半截文本当成品交出去：`polish` / `expand` /
    /// `ship --ai` 拿到返回值就直接覆盖用户原文（见 ai_workflow.rs）。
    #[test]
    fn a_length_capped_reply_is_not_a_finished_article() {
        let json = serde_json::json!({
            "model": "deepseek-chat",
            "choices": [{"message": {"content": "写了一半"}, "finish_reason": "length"}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 4096, "total_tokens": 4106}
        });

        let err = parse_chat_response(4096, Some(200), &json).expect_err("撞上限的回答必须当失败");

        match err {
            AppError::AiOutputTruncated {
                finish,
                cap,
                output_tokens,
            } => {
                assert_eq!(finish, "length");
                assert_eq!(cap, 4096);
                assert_eq!(output_tokens, Some(4096));
            }
            other => panic!("截断被报成了别的错: {other:?}"),
        }
    }

    /// 被内容审查切掉和撞 token 上限是同一类残缺：都不能落盘。
    #[test]
    fn a_content_filtered_reply_is_also_incomplete() {
        let json = serde_json::json!({
            "choices": [{"message": {"content": "写到一半被拦"}, "finish_reason": "content_filter"}]
        });

        let err = parse_chat_response(4096, Some(200), &json).expect_err("审查截断也必须当失败");

        assert!(
            matches!(err, AppError::AiOutputTruncated { ref finish, .. } if finish == "content_filter"),
            "{err:?}"
        );
    }

    /// 报错要把「上限是多少、这次产出了多少」一起说清，否则用户无从判断是该
    /// 缩短输入还是该换模型。两个数字都来自传进去的 `cap` 与响应里的 usage。
    #[test]
    fn the_truncation_message_carries_the_ceiling_and_the_produced_count() {
        let json = serde_json::json!({
            "choices": [{"message": {"content": "半"}, "finish_reason": "length"}],
            "usage": {"completion_tokens": 4096}
        });

        let text = parse_chat_response(4096, Some(200), &json)
            .expect_err("截断")
            .to_string();

        assert!(
            text.contains("the model stopped after 4096 output tokens, at the 4096-token output ceiling set by moonpub"),
            "{text}"
        );
        assert!(text.contains("stopped early (length)"), "{text}");
        assert!(text.contains("nothing was written"), "{text}");
    }

    /// 不同网关的 `finish_reason` 枚举不一样，拿「不认识」当失败会把正常输出
    /// 挡在门外。
    #[test]
    fn an_unexpected_finish_reason_still_returns_the_content() {
        for reason in ["stop", "STOP", "tool_calls", ""] {
            let json = serde_json::json!({
                "choices": [{"message": {"content": "全文"}, "finish_reason": reason}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 2, "total_tokens": 3}
            });

            let reply = parse_chat_response(4096, Some(200), &json)
                .unwrap_or_else(|err| panic!("finish_reason={reason:?} 被当成了失败: {err:?}"));

            assert_eq!(reply.content, "全文");
        }
    }

    /// 整个字段缺失也是常见形态：某些网关只回 content。
    #[test]
    fn a_missing_finish_reason_is_not_a_failure() {
        let json = serde_json::json!({"choices": [{"message": {"content": "全文"}}]});

        let reply =
            parse_chat_response(4096, Some(200), &json).expect("没有 finish_reason 也应放行");

        assert_eq!(reply.content, "全文");
        assert_eq!(reply.finish, None);
        assert_eq!(reply.total_tokens, None);
    }

    /// HTTP 200 + `finish_reason: "stop"` + 空正文：网关说自己讲完了，但一个字都没给。
    /// 这必须是失败而不是「写一个空文件」——`write` / `polish` / `expand` / `ship --ai`
    /// 拿到返回值就直接覆盖用户原文。
    #[test]
    fn an_empty_reply_is_not_permission_to_blank_the_file() {
        let json = serde_json::json!({
            "choices": [{"message": {"content": ""}, "finish_reason": "stop"}]
        });

        let err =
            parse_chat_response(4096, Some(200), &json).expect_err("空正文不能当成成品交出去");

        let message = err.to_string();
        assert!(matches!(err, AppError::AiRequestFailed { .. }), "{message}");
        assert!(message.contains("empty reply"), "{message}");
        assert!(message.contains("nothing was written"), "{message}");
        // 结束原因要一起带出来：「stop + 空」和「content_filter + 空」是两种事故。
        assert!(message.contains("finish_reason: stop"), "{message}");
        assert!(message.contains("HTTP 200"), "状态码要保留: {message}");
    }

    /// 只有空白字符的正文按空处理：落盘后看上去同样是「文章没了」。
    #[test]
    fn a_whitespace_only_reply_counts_as_empty() {
        for blank in [" ", "\n\t ", "\u{3000}"] {
            let json = serde_json::json!({"choices": [{"message": {"content": blank}}]});

            let err = parse_chat_response(4096, Some(200), &json)
                .err()
                .unwrap_or_else(|| panic!("{blank:?} 应被判成空正文"));

            assert!(err.to_string().contains("empty reply"), "{blank:?}: {err}");
        }
    }

    /// 部分网关在鉴权 / 额度失败时回 HTTP 200 + 一个 `error` 体。平台已经把原因
    /// 写在脸上，只报「no content」等于把它丢掉；HTTP 200 这个事实也得带出去。
    #[test]
    fn an_inline_error_body_keeps_the_platform_reason_and_the_status() {
        let json = serde_json::json!({
            "error": {"message": "Insufficient Balance", "type": "insufficient_quota"},
            "choices": []
        });

        let err = parse_chat_response(4096, Some(200), &json).expect_err("没有正文就是失败");

        match err {
            AppError::AiRequestFailed { status, reason } => {
                assert_eq!(status, Some(200));
                assert!(reason.contains("Insufficient Balance"), "{reason}");
            }
            other => panic!("平台原因被报成了别的错: {other:?}"),
        }
    }

    #[test]
    fn a_reply_without_content_or_error_says_so() {
        let json = serde_json::json!({"choices": [{"message": {}}]});

        let err = parse_chat_response(4096, Some(200), &json).expect_err("没有正文就是失败");

        match err {
            AppError::AiRequestFailed { reason, .. } => {
                assert_eq!(reason, "AI API returned no content");
            }
            other => panic!("缺正文被报成了别的错: {other:?}"),
        }
    }

    /// 回执只在平台真的给了数字时才印：字段缺失时打 `tokens ?+?=` 是噪声，
    /// 而「这一次没花 token」也不是可以下的结论。
    #[test]
    fn receipt_line_prints_only_what_the_platform_actually_said() {
        let full = AiReply {
            content: "x",
            finish: Some("stop"),
            model: Some("deepseek-chat"),
            prompt_tokens: Some(10),
            completion_tokens: Some(20),
            total_tokens: Some(99),
        };
        assert_eq!(
            receipt_line(&full).as_deref(),
            // 有 P+C 就不重复印 total：加法已经给了同样的信息。
            Some("ai: model=deepseek-chat finish=stop tokens 10+20=30"),
            "{full:?}"
        );

        let only_total = AiReply {
            content: "x",
            finish: None,
            model: None,
            prompt_tokens: None,
            completion_tokens: None,
            total_tokens: Some(30),
        };
        assert_eq!(receipt_line(&only_total).as_deref(), Some("ai: tokens=30"));

        let silent = AiReply {
            content: "x",
            finish: None,
            model: None,
            prompt_tokens: None,
            completion_tokens: None,
            total_tokens: None,
        };
        assert_eq!(receipt_line(&silent), None);

        // 空串字段不能当事实印出来：`model=` 这种半截信息比没有更误导。
        let blank = AiReply {
            content: "x",
            finish: Some(" "),
            model: Some(""),
            prompt_tokens: None,
            completion_tokens: Some(5),
            total_tokens: None,
        };
        assert_eq!(receipt_line(&blank), None);
    }

    /// 平台写在状态体里的原因必须原样带出来——「额度用尽」「key 无效」「被限流」
    /// 的处置完全不同，只报一个 HTTP 码等于让人猜。
    #[test]
    fn a_provider_error_body_survives_into_the_reason() {
        let body = r#"{"error":{"message":"You exceeded your current quota","code":"insufficient_quota"}}"#;

        let reason = provider_failure_reason(Some(402), body);

        assert!(
            reason.contains("You exceeded your current quota"),
            "{reason}"
        );
        assert!(reason.contains("insufficient_quota"), "{reason}");
    }

    /// 传输层失败没有状态码，不能凭空写一个；错误文本本身就是原因。
    #[test]
    fn a_transport_failure_keeps_its_text_without_an_invented_status() {
        let reason = provider_failure_reason(None, "dns error: no nameservers found");

        assert_eq!(reason, "dns error: no nameservers found");
        assert!(!reason.contains("HTTP"), "{reason}");
    }

    /// ureq 的 `Display` 会带上完整 URL（含 query），拼进报错前必须过一道脱敏。
    #[test]
    fn a_transport_failure_never_leaks_a_url_secret() {
        let reason = provider_failure_reason(
            None,
            "https://api.deepseek.com/v1/chat/completions?api_key=sk-SECRET: Network Error",
        );

        assert!(!reason.contains("sk-SECRET"), "{reason}");
        assert!(reason.contains("api_key=***"), "{reason}");
    }

    #[test]
    fn a_blank_error_body_says_so_instead_of_printing_nothing() {
        assert_eq!(
            provider_failure_reason(Some(500), "   \n "),
            "the provider returned no reason in the response body"
        );
        assert_eq!(
            provider_failure_reason(None, "   "),
            "the AI endpoint could not be reached"
        );
    }

    /// 网关回一页 HTML（限流页 / 登录墙）时给的是截断预览，不是整页 dump。
    #[test]
    fn an_html_error_body_is_previewed_not_dumped() {
        let body = format!("<html><body>{}</body></html>", "x".repeat(2000));

        let reason = provider_failure_reason(Some(429), &body);

        assert!(reason.starts_with("<html>"), "{reason}");
        assert!(reason.ends_with('…'), "{reason}");
        assert!(
            reason.chars().count() <= 210,
            "预览没收敛: {} chars",
            reason.chars().count()
        );
    }
}
