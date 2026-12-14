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

## 标题技巧

公众号标题要有钩子，但钩子必须来自文章里真实存在的东西，不能套空壳句式。

好的标题：
- "满屏绿勾的 CI，为什么还有 120 行点不开？"——具体场景 + 正文里真实出现的数字
- "我盯了那个 ok 几秒，差点放过一道没跑的门禁"——作者真实做过的一件事
- "不是测试没抓住，是没人再问"——正文里原有的反差句

不好的标题（不要写）：
- "总是读完就忘？这个方法让你记住了90%"——痛点空壳，90% 没有出处
- "这本书我读了3遍，总结出5条真相"——不是书评，遍数和条数都是编的
- "致每一个还在坚持的人"——谁都能用，等于没说

标题硬规则：
- 标题里的每个数字都必须能在正文里找到；找不到就不写数字
- 不用"总是""致所有""这里有答案""的真相"这类通用句式
- 不制造正文里没有的冲突和悬念
- 读者看完标题，应该知道文章讲的具体是什么，而不只是感到某种情绪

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
7. 标题只在与正文不符或明显空洞时才改；改的时候从正文里找具体的钩子（真实数字、真实场景、正文原有的反差句），不得编造正文里没有的数字或冲突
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
            _ => Err(AppError::PushFailed {
                message: format!(
                    "Unknown AI provider: {s} (supported: deepseek, openai; set [ai] provider in moonpub.toml)"
                ),
                ip_hint: None,
            }),
        }
    }
}

pub fn api_key(provider: AiProvider) -> Result<String, AppError> {
    std::env::var(provider.env_var_name())
        .or_else(|_| std::env::var("AI_API_KEY"))
        .map_err(|_| {
            AppError::MissingValueString(format!(
                "{} environment variable (or AI_API_KEY)",
                provider.env_var_name()
            ))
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
        return Ok(clean_model_output(&mock, user));
    }

    let model = model.unwrap_or_else(|| provider.default_model());
    let body = serde_json::json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
        "temperature": 0.7,
        "max_tokens": 4096
    });

    send_ai_request(provider, body, api_key).map(|content| clean_model_output(&content, user))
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
        return Ok(clean_model_output(&mock, user));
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
        "max_tokens": 2048
    });

    send_ai_request(provider, body, api_key).map(|content| clean_model_output(&content, user))
}

fn send_ai_request(
    provider: AiProvider,
    body: serde_json::Value,
    api_key: &str,
) -> Result<String, AppError> {
    let resp = crate::http_client::agent_for_with(provider.base_url(), AI_TIMEOUTS)?
        .post(provider.base_url())
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {api_key}"))
        .send_json(body)
        .map_err(|e| AppError::PushFailed {
            // API key 在 `Authorization` 头里、不在 URL 里，但 ureq 的 `Display` 会把
            // 完整 URL 写进错误串——统一走 `error_text`，别让任何一条通道自己决定
            // 「这条 URL 应该没事」。
            message: format!(
                "AI API request failed: {}",
                crate::http_client::error_text(&e)
            ),
            ip_hint: None,
        })?;

    let json: serde_json::Value = resp.into_json().map_err(|e| AppError::PushFailed {
        message: format!("AI API parse error: {e}"),
        ip_hint: None,
    })?;

    let content = json["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| AppError::PushFailed {
            message: "AI API returned no content".into(),
            ip_hint: None,
        })?;

    Ok(content.to_owned())
}

const REASONING_TAG_NAMES: [&str; 4] = ["think", "thinking", "reasoning", "thought"];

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
        .map_err(|e| {
            AppError::ImageGenerationFailed(format!(
                "AI image generation request failed: {}",
                crate::http_client::error_text(&e)
            ))
        })?;
    let json: serde_json::Value = response.into_json().map_err(|e| {
        AppError::ImageGenerationFailed(format!("AI image generation response parse failed: {e}"))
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
        assert!(api_key(AiProvider::DeepSeek).is_err());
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
            AppError::PushFailed { message, .. } => {
                assert!(message.contains("Unknown AI provider"));
                // 合法值与改哪儿都得在错误里：只说「Unknown」等于让人去猜。
                assert!(message.contains("deepseek"), "{message}");
                assert!(message.contains("openai"), "{message}");
                assert!(message.contains("[ai] provider"), "{message}");
            }
            _ => panic!("Expected PushFailed error, got {err:?}"),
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
}
