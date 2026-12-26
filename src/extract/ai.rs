//! `extract` 的 AI 分析：摘要、开场钩子、口播稿改写、翻译与图片 OCR。
//!
//! 所有调用都显式走用户配置的 AI 通道（`[ai]` 或环境变量），默认关闭；
//! 提示词把「只依据给定文稿、不编造数字/案例、不使用绝对化用语」写成硬约束。
//! OCR 复用既有 `call_ai_with_images` 的 5 张 / 8 MiB 单张 / 20 MiB 总量限制。

use std::fs;
use std::path::PathBuf;

use crate::ai::{AiProvider, call_ai, call_ai_with_images};
use crate::config::Config;
use crate::error::AppError;

use super::transcript::Transcript;
use super::{SourceBrief, extract_error};

pub(crate) struct AiSettings {
    pub provider: AiProvider,
    pub model: String,
    pub api_key: String,
}

impl AiSettings {
    pub(crate) fn resolve(cfg: &Config) -> Result<Self, AppError> {
        let (provider, model, api_key) = crate::ai_workflow::resolve_ai_config(cfg)?;
        Ok(Self {
            provider,
            model,
            api_key,
        })
    }
}

#[derive(Debug)]
pub(crate) struct Generated {
    pub text: String,
    pub input_truncated: bool,
}

pub(crate) const MAX_AI_TRANSCRIPT_CHARS: usize = 60_000;
const TRANSLATE_CHUNK_CHARS: usize = 12_000;
const MAX_OCR_IMAGES: usize = 5;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 20 * 1024 * 1024;

pub(crate) const EXTRACT_SYSTEM_PROMPT: &str = r#"你是严谨的内容拆解与改写助手。只依据用户提供的元数据与文稿工作：
1. 不编造文稿里没有的事实、数字、案例、身份或引语；缺失的信息写「原文未说明」。
2. 不使用「最」「第一」「100%」「绝对」等广告法高危绝对化表述；不承诺收益或疗效；不夸大。
3. 保留原文的时间顺序与核心观点；翻译时不增删、不总结，保留时间戳与专有名词。
4. 输出使用清晰的 Markdown，不写开场客套、自我评价或与任务无关的说明。"#;

const OCR_SYSTEM_PROMPT: &str = r#"你是图片文字转写助手。只转写图片中可见的文字：
1. 保留原有顺序与版面结构（标题、段落、列表、按钮/价格文字）。
2. 无法辨认的字写成 `[无法确认]`，不要猜测或补全。
3. 不描述画面里没有文字的内容，不添加解释或评论。
4. 使用 Markdown，按图片顺序分节。"#;

pub(crate) fn summarize(
    settings: &AiSettings,
    brief: &SourceBrief,
    transcript: &Transcript,
) -> Result<Generated, AppError> {
    let (body, truncated) = prompt_transcript(transcript);
    let user = format!(
        "{}\n\n请拆解以下内容，严格使用这些小节：\n\
         ## 一句话概括（不超过 60 字）\n\
         ## 内容结构（按时间顺序；每段标出对应时间点，原文没有时间戳就写「原文未标注时间」）\n\
         ## 核心观点（3-5 条）\n\
         ## 案例与论据（只列原文出现过的）\n\
         ## 可迁移的创作手法（只写原文实际的做法）\n\
         ## 事实边界（列出原文未说明、不能推断的内容）\n\n{body}",
        brief_block(brief)
    );
    let text = call_text(settings, &user)?;
    Ok(Generated {
        text,
        input_truncated: truncated,
    })
}

pub(crate) fn hooks(
    settings: &AiSettings,
    brief: &SourceBrief,
    transcript: &Transcript,
    count: usize,
) -> Result<Generated, AppError> {
    let (body, truncated) = prompt_transcript(transcript);
    let user = format!(
        "{}\n\n请基于以上文稿，写 {count} 条适合短视频开场 3 秒的钩子改写。\n\
         每条使用以下格式：\n\n\
         ### 钩子 {n}（类型：悬念 / 反差 / 数字 / 场景 / 痛点，任选其一）\n\
         - 钩子：不超过 30 字\n\
         - 依据：指出原文中的哪句话或哪个时间点\n\
         - 使用提醒：口播时必须保留的事实\n\n\
         要求：每条角度不同；数字、结论和案例必须来自原文；不编造；不使用绝对化或承诺性用语；\
         不歪曲原意；不写站外导流或联系方式。\n\n{body}",
        brief_block(brief),
        n = 1
    );
    let text = call_text(settings, &user)?;
    Ok(Generated {
        text,
        input_truncated: truncated,
    })
}

pub(crate) fn rewrite_script(
    settings: &AiSettings,
    brief: &SourceBrief,
    transcript: &Transcript,
) -> Result<Generated, AppError> {
    let (body, truncated) = prompt_transcript(transcript);
    let user = format!(
        "{}\n\n请把以上文稿改写成一篇完整、可直接口播的短视频脚本（Markdown，标明这是「改写稿」）：\n\
         - 开头 3 秒：基于原文直接进入问题或冲突，不编造新事实\n\
         - 正文：按时间或逻辑分段，保留原文的事实、数字与案例，可标出建议删减的段落\n\
         - 结尾：基于原文收束，可给行动建议，但不得新增原文没有的承诺\n\
         - 语言自然适合口播，不使用绝对化用语；不虚构作者身份或数据\n\n{body}",
        brief_block(brief)
    );
    let text = call_text(settings, &user)?;
    Ok(Generated {
        text,
        input_truncated: truncated,
    })
}

pub(crate) fn translate(
    settings: &AiSettings,
    brief: &SourceBrief,
    transcript: &Transcript,
    target: &str,
) -> Result<Generated, AppError> {
    let chunks = transcript_chunks(transcript, TRANSLATE_CHUNK_CHARS);
    let mut translated = Vec::new();
    for chunk in chunks {
        let user = format!(
            "{}\n\n请把下面的带时间轴文稿逐行/逐段翻译为 {target}。\n\
             保留每一行的时间戳（`[mm:ss]` 或 `[h:mm:ss]`）原样不动；不增删内容，不合并或拆分时间戳；\
             专有名词与数字保持准确。只输出译文。\n\n{chunk}",
            brief_block(brief)
        );
        translated.push(call_text(settings, &user)?.trim().to_owned());
    }
    Ok(Generated {
        text: translated.join("\n\n"),
        input_truncated: false,
    })
}

pub(crate) fn ocr_images(
    settings: &AiSettings,
    images: &[PathBuf],
    warnings: &mut Vec<String>,
) -> Result<String, AppError> {
    if settings.provider != AiProvider::OpenAi {
        return Err(AppError::PhotoVisionProviderUnsupported);
    }
    let usable = filter_ocr_images(images, warnings);
    if usable.is_empty() {
        return Err(extract_error(
            "没有可 OCR 的图片（支持 jpg/jpeg/png/webp，单张不超过 8 MiB）",
            "提供本地图片/图片目录，或确认链接有可下载的封面",
        ));
    }
    let chunks = ocr_chunks(&usable);
    let mut sections = Vec::new();
    for chunk in chunks {
        let names = chunk
            .iter()
            .map(|path| file_name(path))
            .collect::<Vec<_>>()
            .join("、");
        let listing = chunk
            .iter()
            .enumerate()
            .map(|(index, path)| format!("{}. {}", index + 1, file_name(path)))
            .collect::<Vec<_>>()
            .join("\n");
        let user = format!(
            "请转写以下 {} 张图片中的文字，按顺序输出：\n{listing}\n\n\
             每张图片用 `## 图片 {n}：<文件名>` 分节，只输出转写结果。",
            chunk.len(),
            n = 1
        );
        let text = call_ai_with_images(
            settings.provider,
            Some(&settings.model),
            OCR_SYSTEM_PROMPT,
            &user,
            &chunk,
            &settings.api_key,
        )?;
        sections.push(format!("## 图片：{names}\n\n{}", text.trim()));
    }
    Ok(sections.join("\n\n"))
}

fn filter_ocr_images(images: &[PathBuf], warnings: &mut Vec<String>) -> Vec<PathBuf> {
    let mut usable = Vec::new();
    for path in images {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            warnings.push(format!(
                "OCR 跳过不支持的图片格式：{}",
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            ));
            continue;
        }
        match fs::metadata(path) {
            Ok(metadata) if metadata.len() > MAX_IMAGE_BYTES as u64 => {
                warnings.push(format!("OCR 跳过超过 8 MiB 的图片：{}", file_name(path)));
            }
            Ok(_) => usable.push(path.clone()),
            Err(error) => warnings.push(format!(
                "OCR 跳过无法读取的图片 {}：{error}",
                path.display()
            )),
        }
    }
    usable
}

fn ocr_chunks(images: &[PathBuf]) -> Vec<Vec<PathBuf>> {
    let mut chunks: Vec<Vec<PathBuf>> = Vec::new();
    let mut current: Vec<PathBuf> = Vec::new();
    let mut current_bytes = 0u64;
    for path in images {
        let size = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let full = current.len() >= MAX_OCR_IMAGES || current_bytes + size > MAX_TOTAL_BYTES as u64;
        if full && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
            current_bytes = 0;
        }
        current.push(path.clone());
        current_bytes += size;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn brief_block(brief: &SourceBrief) -> String {
    let mut lines = vec![
        format!("标题：{}", brief.title),
        format!("平台：{}", brief.platform),
    ];
    if let Some(author) = &brief.author {
        lines.push(format!("作者：{author}"));
    }
    if let Some(duration) = brief.duration_secs {
        lines.push(format!("时长：{duration:.1} 秒"));
    }
    if let Some(url) = &brief.source_url {
        lines.push(format!("来源链接：{url}"));
    }
    if let Some(description) = &brief.description {
        lines.push(format!("简介：{description}"));
    }
    format!("【元数据】\n{}", lines.join("\n"))
}

fn prompt_transcript(transcript: &Transcript) -> (String, bool) {
    let markdown = transcript.timestamped_markdown();
    let (text, truncated) = truncate_chars(&markdown, MAX_AI_TRANSCRIPT_CHARS);
    let label = match &transcript.lang {
        Some(lang) => format!("【文稿】（来源：{}，语言：{lang}）", transcript.source),
        None => format!("【文稿】（来源：{}）", transcript.source),
    };
    let notice = if truncated {
        format!(
            "\n（注意：原稿超过 {MAX_AI_TRANSCRIPT_CHARS} 字，以下只包含前 {MAX_AI_TRANSCRIPT_CHARS} 字；请在输出里注明分析范围有限。）"
        )
    } else {
        String::new()
    };
    (format!("{label}{notice}\n{text}"), truncated)
}

fn transcript_chunks(transcript: &Transcript, max_chars: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    for line in transcript.timestamped_markdown().lines() {
        let line_chars = line.chars().count() + 1;
        if !current.is_empty() && current_chars + line_chars > max_chars {
            chunks.push(std::mem::take(&mut current));
            current_chars = 0;
        }
        current.push_str(line);
        current.push('\n');
        current_chars += line_chars;
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

fn truncate_chars(text: &str, max: usize) -> (String, bool) {
    let mut out = String::new();
    for (index, ch) in text.chars().enumerate() {
        if index >= max {
            return (out, true);
        }
        out.push(ch);
    }
    (out, false)
}

fn call_text(settings: &AiSettings, user: &str) -> Result<String, AppError> {
    let text = call_ai(
        settings.provider,
        Some(&settings.model),
        EXTRACT_SYSTEM_PROMPT,
        user,
        &settings.api_key,
    )?;
    Ok(text.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{last_test_ai_prompt, set_test_ai_response};
    use crate::extract::transcript::Transcript;

    fn settings(provider: AiProvider) -> AiSettings {
        AiSettings {
            provider,
            model: "test-model".to_owned(),
            api_key: "test-key".to_owned(),
        }
    }

    fn transcript() -> Transcript {
        Transcript {
            cues: vec![
                crate::extract::transcript::Cue {
                    secs: Some(0.0),
                    end_secs: None,
                    text: "你知道吗".to_owned(),
                },
                crate::extract::transcript::Cue {
                    secs: Some(2.0),
                    end_secs: None,
                    text: "90% 的人第一步就错了".to_owned(),
                },
            ],
            source: "platform-subtitle".to_owned(),
            lang: Some("zh".to_owned()),
        }
    }

    fn brief() -> SourceBrief {
        SourceBrief {
            title: "测试标题".to_owned(),
            platform: "douyin".to_owned(),
            author: Some("作者".to_owned()),
            duration_secs: Some(12.0),
            source_url: Some("https://example.com/v".to_owned()),
            description: Some("简介".to_owned()),
        }
    }

    #[test]
    fn summarize_prompt_contains_grounding_rules() {
        set_test_ai_response(Some("## 一句话概括\n测试"));
        let generated =
            summarize(&settings(AiProvider::DeepSeek), &brief(), &transcript()).expect("summarize");
        set_test_ai_response(None);
        assert!(generated.text.contains("一句话概括"));
        assert!(!generated.input_truncated);
        let prompt = last_test_ai_prompt().expect("prompt");
        assert!(EXTRACT_SYSTEM_PROMPT.contains("不编造文稿里没有的事实"));
        assert!(prompt.contains("事实边界"));
        assert!(prompt.contains("[00:02] 90% 的人第一步就错了"));
        assert!(prompt.contains("来源链接：https://example.com/v"));
    }

    #[test]
    fn hooks_prompt_asks_for_requested_count() {
        set_test_ai_response(Some("### 钩子 1"));
        let generated =
            hooks(&settings(AiProvider::DeepSeek), &brief(), &transcript(), 7).expect("hooks");
        set_test_ai_response(None);
        assert!(generated.text.contains("钩子"));
        let prompt = last_test_ai_prompt().expect("prompt");
        assert!(prompt.contains("写 7 条"));
    }

    #[test]
    fn long_transcript_is_truncated_with_notice() {
        set_test_ai_response(Some("ok"));
        let long = Transcript {
            cues: vec![crate::extract::transcript::Cue {
                secs: None,
                end_secs: None,
                text: "字".repeat(MAX_AI_TRANSCRIPT_CHARS + 10),
            }],
            source: "local-transcript".to_owned(),
            lang: None,
        };
        let generated = summarize(&settings(AiProvider::DeepSeek), &brief(), &long).expect("sum");
        set_test_ai_response(None);
        assert!(generated.input_truncated);
        let prompt = last_test_ai_prompt().expect("prompt");
        assert!(prompt.contains("分析范围有限"));
    }

    #[test]
    fn translate_chunks_and_preserves_timestamps_in_prompt() {
        set_test_ai_response(Some("[00:00] translated"));
        let generated = translate(
            &settings(AiProvider::DeepSeek),
            &brief(),
            &transcript(),
            "English",
        )
        .expect("translate");
        set_test_ai_response(None);
        assert!(generated.text.contains("translated"));
        let prompt = last_test_ai_prompt().expect("prompt");
        assert!(prompt.contains("翻译为 English"));
        assert!(prompt.contains("[00:00] 你知道吗"));
    }

    #[test]
    fn ocr_requires_openai_provider() {
        let mut warnings = Vec::new();
        let error = ocr_images(&settings(AiProvider::DeepSeek), &[], &mut warnings)
            .expect_err("deepseek must fail vision");
        assert!(matches!(error, AppError::PhotoVisionProviderUnsupported));
    }

    #[test]
    fn ocr_uses_mock_openai_vision_and_skips_unsupported() {
        let root = crate::test_helpers::temp_root("extract-ocr").expect("temp root");
        let image = root.join("note.png");
        let gif = root.join("anim.gif");
        fs::write(&image, b"fake png").expect("write image");
        fs::write(&gif, b"GIF89a").expect("write gif");
        set_test_ai_response(Some("标题文字\n[无法确认]"));
        let mut warnings = Vec::new();
        let text = ocr_images(
            &settings(AiProvider::OpenAi),
            &[image.clone(), gif],
            &mut warnings,
        )
        .expect("ocr mock");
        set_test_ai_response(None);
        assert!(text.contains("note.png"));
        assert!(text.contains("标题文字"));
        assert_eq!(warnings.len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn ocr_errors_when_no_usable_images() {
        let root = crate::test_helpers::temp_root("extract-ocr-empty").expect("temp root");
        let gif = root.join("anim.gif");
        fs::write(&gif, b"GIF89a").expect("write gif");
        let mut warnings = Vec::new();
        let error = ocr_images(&settings(AiProvider::OpenAi), &[gif], &mut warnings)
            .expect_err("should fail");
        assert!(matches!(error, AppError::ExtractFailed { .. }));
        let _ = fs::remove_dir_all(root);
    }
}
