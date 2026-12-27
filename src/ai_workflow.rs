use std::fs;
use std::path::{Path, PathBuf};

use crate::article::{mark_ai_generated, parse_frontmatter, resolve_article_path};
use crate::config::Config;
use crate::draft::{DraftWriteAction, write_article_file, write_or_update_article_file};
use crate::error::AppError;
use crate::ship::ship_article;

pub(crate) fn resolve_ai_config(
    cfg: &Config,
) -> Result<(crate::ai::AiProvider, String, String), AppError> {
    let provider = cfg
        .ai_provider
        .as_deref()
        .unwrap_or("deepseek")
        .parse::<crate::ai::AiProvider>()?;
    let model = cfg
        .ai_model
        .clone()
        .unwrap_or_else(|| provider.default_model().to_owned());
    let api_key = cfg
        .ai_api_key
        .clone()
        .map(Ok)
        .unwrap_or_else(|| crate::ai::api_key(provider))?;
    Ok((provider, model, api_key))
}

pub struct DraftOutput {
    pub path: PathBuf,
    pub action: DraftWriteAction,
    pub message: String,
}

pub fn write_article(articles_dir: &Path, cfg: &Config, idea: &str) -> Result<String, AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let user_prompt = write_article_prompt(idea);
    let article = crate::ai::call_ai(
        provider,
        Some(&model),
        crate::ai::ARTICLE_SYSTEM_PROMPT,
        &user_prompt,
        &api_key,
    )?;
    let path = write_article_file(articles_dir, idea, &mark_ai_generated(&article))?;
    Ok(format!("generated\n  {}", path.display()))
}

/// `write` 的 user prompt：既有要求原样保留，末尾追加「动笔前判断」段。
fn write_article_prompt(idea: &str) -> String {
    format!(
        "请根据以下想法，写一篇微信公众号文章。\n\n想法：{idea}\n\n要求：800-2000字，有明确的标题和结构。\n\n{brief}",
        brief = crate::ai_brief::PRE_WRITE_BRIEF
    )
}

pub fn draft_from_inbox(
    articles_dir: &Path,
    cfg: &Config,
    inbox: &Path,
) -> Result<DraftOutput, AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let inbox_path = resolve_article_path(articles_dir, inbox);
    let content = read_article(&inbox_path)?;
    let title = inbox_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("未命名素材");
    let user_prompt = draft_from_inbox_prompt(&content);
    let article = crate::ai::call_ai(
        provider,
        Some(&model),
        crate::ai::ARTICLE_SYSTEM_PROMPT,
        &user_prompt,
        &api_key,
    )?;
    let marked = mark_ai_generated(&article);
    let traced = crate::draft_provenance::attach_inbox_provenance(
        articles_dir,
        &inbox_path,
        &content,
        &marked,
    );
    let output = write_or_update_article_file(articles_dir, title, &traced)?;
    Ok(DraftOutput {
        message: draft_from_inbox_message(&output.path, output.action),
        path: output.path,
        action: output.action,
    })
}

pub fn add_photo_vision_to_inbox(
    cfg: &Config,
    inbox: &Path,
    image_paths: &[PathBuf],
) -> Result<(), AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let content = read_article(inbox)?;
    let filenames = image_paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let prompt =
        format!("请分析以下照片，并严格按文件名逐项输出可见信息。\n\n文件列表：\n{filenames}");
    let analysis = crate::ai::call_ai_with_images(
        provider,
        Some(&model),
        crate::ai::PHOTO_VISION_SYSTEM_PROMPT,
        &prompt,
        image_paths,
        &api_key,
    )?;
    let section = format!(
        "<!-- moonpub-photo-vision:start -->\n\n## 图像可见信息（AI，需人工核对）\n\n以下内容仅来自图像模型的可见信息判断；不确定项不能当作事实。\n\n{analysis}\n\n<!-- moonpub-photo-vision:end -->"
    );
    write_article_content(inbox, &replace_photo_vision_section(&content, &section))
}

fn draft_from_inbox_message(path: &Path, action: DraftWriteAction) -> String {
    let draft = path.display();
    format!(
        "draft {}\n  {draft}\n  next: moonpub push {draft} --render",
        action.as_str()
    )
}

pub fn polish_article(
    articles_dir: &Path,
    cfg: &Config,
    article: &Path,
) -> Result<String, AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let art_path = resolve_article_path(articles_dir, article);
    let content = read_article(&art_path)?;
    let polished = crate::ai::call_ai(
        provider,
        Some(&model),
        crate::ai::POLISH_SYSTEM_PROMPT,
        &polish_prompt(&content),
        &api_key,
    )?;
    write_article_content(&art_path, &mark_ai_generated(&polished))?;
    Ok(format!("polished\n  {}", art_path.display()))
}

pub fn expand_article(
    articles_dir: &Path,
    cfg: &Config,
    article: &Path,
) -> Result<String, AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let art_path = resolve_article_path(articles_dir, article);
    let content = read_article(&art_path)?;
    let expanded = crate::ai::call_ai(
        provider,
        Some(&model),
        crate::ai::EXPAND_SYSTEM_PROMPT,
        &expand_prompt(&content),
        &api_key,
    )?;
    let output = expanded_article_output(&content, &expanded);
    write_article_content(&art_path, &mark_ai_generated(&output))?;
    Ok(format!("expanded\n  {}", art_path.display()))
}

/// `--suggest` 模式：复用完全相同的 prompt 和通道，但把结果交给 `suggest` 落成
/// 独立建议稿与 diff，绝不覆盖作者原文。
pub fn polish_article_suggest(
    articles_dir: &Path,
    cfg: &Config,
    article: &Path,
    json: bool,
) -> Result<String, AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let art_path = resolve_article_path(articles_dir, article);
    let content = read_article(&art_path)?;
    let polished = crate::ai::call_ai(
        provider,
        Some(&model),
        crate::ai::POLISH_SYSTEM_PROMPT,
        &polish_prompt(&content),
        &api_key,
    )?;
    crate::suggest::write_suggestion(
        articles_dir,
        article,
        crate::suggest::SuggestAction::Polish,
        &mark_ai_generated(&polished),
        json,
    )
}

pub fn expand_article_suggest(
    articles_dir: &Path,
    cfg: &Config,
    article: &Path,
    json: bool,
) -> Result<String, AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let art_path = resolve_article_path(articles_dir, article);
    let content = read_article(&art_path)?;
    let expanded = crate::ai::call_ai(
        provider,
        Some(&model),
        crate::ai::EXPAND_SYSTEM_PROMPT,
        &expand_prompt(&content),
        &api_key,
    )?;
    let prepared = mark_ai_generated(&expanded_article_output(&content, &expanded));
    crate::suggest::write_suggestion(
        articles_dir,
        article,
        crate::suggest::SuggestAction::Expand,
        &prepared,
        json,
    )
}

fn polish_prompt(content: &str) -> String {
    format!("请润色以下文章：\n\n{content}")
}

fn expand_prompt(content: &str) -> String {
    format!("请将以下读书笔记展开为一篇完整的微信公众号文章。\n\n笔记内容：\n\n{content}")
}

pub fn ship_ai_article(
    articles_dir: &Path,
    config_path: Option<&Path>,
    cfg: &Config,
    article: &Path,
    style: Option<&str>,
) -> Result<String, AppError> {
    let (provider, model, api_key) = resolve_ai_config(cfg)?;
    let art_path = resolve_article_path(articles_dir, article);
    let content = read_article(&art_path)?;
    let polished = crate::ai::call_ai(
        provider,
        Some(&model),
        crate::ai::POLISH_SYSTEM_PROMPT,
        &polish_prompt(&content),
        &api_key,
    )?;
    write_article_content(&art_path, &mark_ai_generated(&polished))?;
    ship_article(articles_dir, config_path, &art_path, style)
}

fn read_article(path: &Path) -> Result<String, AppError> {
    fs::read_to_string(path).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn write_article_content(path: &Path, content: &str) -> Result<(), AppError> {
    // 落盘前的第二道闸。主保证在 `ai::finish_model_output`（通道出口不交回空正文），
    // 这里只覆盖本函数服务的四个调用点：`photo-vision`（写 Inbox）/ `polish` / `expand` /
    // `ship --ai`。`write` 与 `draft` 走的是 `src/draft.rs:write_article_file` /
    // `write_or_update_article_file`，不经过这里——所以「不要用空内容落盘」不能只挂在
    // 这一个函数上，否则新增一条落盘路径就会静默绕过。`expand` 还会先把正文包进
    // frontmatter（`expanded_article_output`），空串到这一层已经不为空，同样靠通道出口兜。
    if content.trim().is_empty() {
        return Err(AppError::AiRequestFailed {
            status: None,
            reason: "the AI channel produced no text; nothing was written".to_owned(),
        });
    }

    fs::write(path, content).map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn replace_photo_vision_section(content: &str, section: &str) -> String {
    const START: &str = "<!-- moonpub-photo-vision:start -->";
    const END: &str = "<!-- moonpub-photo-vision:end -->";
    if let Some(start) = content.find(START)
        && let Some(end) = content[start..].find(END)
    {
        let after = start + end + END.len();
        return format!("{}{}{}", &content[..start], section, &content[after..]);
    }
    format!("{}\n\n{}\n", content.trim_end(), section)
}

fn draft_from_inbox_prompt(content: &str) -> String {
    let front = parse_frontmatter(content);
    let source_hint = match front.title.as_deref() {
        _ if content.contains("source: photos") => {
            "如果这是一份照片素材稿，请优先写成生活记录或图文日记：基于照片清单、时间和文件信息整理，不要脑补照片里发生了什么。允许保留朴素、短小、留白的表达。"
        }
        _ if content.contains("source: feishu-minutes") => {
            "如果这是一份飞书秒记或语音转写，请按 `spoken-note` 口述随记配方整理：frontmatter 里优先写 `theme: mist`；正文优先使用 `:::intro`、`:::letter-card`、`:::summary`、`:::closing-card`。保留口语感和现场感，只做必要整理，不要拔高成立意过重的文章。"
        }
        _ => "按素材真实信息整理成可编辑草稿，不要硬凑成长文。",
    };
    format!(
        "请把以下 Inbox 素材整理成一篇可继续编辑的微信公众号草稿。\n\n\
要求：\n\
1. 必须基于原始素材，实事求是，不要编造人物、地点、事件或结论。\n\
2. 保留作者随口记录的真实感，只做必要整理，不要过度修饰和拔高。\n\
3. 如果素材信息不足，就写成短文或记录，不要硬凑长篇。\n\
4. 输出必须包含 YAML frontmatter，并适合后续 moonpub render。\n\
5. 正文尽量自然分段，可以使用 :::intro 和 :::summary，但不要制造夸张标题党。\n\n\
来源补充要求：\n\
{source_hint}\n\n\
{brief}\n\n\
Inbox 素材：\n\n{content}",
        brief = crate::ai_brief::PRE_WRITE_BRIEF
    )
}

fn expanded_article_output(original: &str, expanded: &str) -> String {
    let front = if original.starts_with("---") {
        original
            .lines()
            .skip(1)
            .take_while(|line| line.trim() != "---")
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    } else {
        String::new()
    };

    if front.is_empty() {
        expanded.to_owned()
    } else {
        format!("---\n{front}---\n\n{expanded}")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use crate::config::Config;
    use crate::draft::{DraftWriteAction, write_or_update_article_file};
    use crate::error::AppError;
    use crate::test_helpers::temp_root;
    use crate::xhs_longform::{XhsLongformError, XhsLongformOptions, run_xhs_longform};

    use super::{
        add_photo_vision_to_inbox, draft_from_inbox, draft_from_inbox_message,
        draft_from_inbox_prompt, expand_article, expand_article_suggest, expanded_article_output,
        polish_article, polish_article_suggest, ship_ai_article, write_article,
        write_article_content, write_article_prompt,
    };

    #[test]
    fn expanded_output_preserves_original_frontmatter() {
        let original = "---\ntitle: Demo\ndigest: Keep me\n---\n\nrough notes";
        let expanded = "polished body";

        let output = expanded_article_output(original, expanded);

        assert_eq!(
            output,
            "---\ntitle: Demo\ndigest: Keep me\n---\n\npolished body"
        );
    }

    #[test]
    fn draft_from_inbox_prompt_preserves_factual_constraints() {
        let prompt = draft_from_inbox_prompt("原始转写");

        assert!(prompt.contains("实事求是"));
        assert!(prompt.contains("不要编造"));
        assert!(prompt.contains("不要过度修饰"));
        assert!(prompt.contains("信息不足"));
        assert!(prompt.contains("原始转写"));
    }

    #[test]
    fn draft_from_inbox_prompt_adds_photo_specific_guidance() {
        let prompt = draft_from_inbox_prompt(
            "---\nsource: photos\ntitle: 生活照片\n---\n\n# 生活照片\n\n## 照片清单\n\n- a.jpg",
        );

        assert!(prompt.contains("照片素材稿"));
        assert!(prompt.contains("图文日记"));
        assert!(prompt.contains("不要脑补"));
    }

    #[test]
    fn draft_from_inbox_prompt_adds_feishu_spoken_note_layout_guidance() {
        let prompt = draft_from_inbox_prompt(
            "---\nsource: feishu-minutes\ntype: voice-note\nsource_title: 晚间散步\n---\n\n# 晚间散步\n\n## 原始转写\n\n今天边走边想了一件事。",
        );

        assert!(prompt.contains("spoken-note"));
        assert!(prompt.contains("theme: mist"));
        assert!(!prompt.contains("theme: letter"));
        assert!(prompt.contains(":::letter-card"));
        assert!(prompt.contains(":::summary"));
        assert!(prompt.contains(":::closing-card"));
        assert!(prompt.contains("保留口语感"));
    }

    /// 飞书提示引导的主题不得落在被否决的黄色系里（判据取自 `theme::YELLOWISH_THEMES`）。
    ///
    /// 2026-12-13 修的真实缺陷：提示里写的是 `theme: letter`，而 `letter` 在
    /// `YELLOWISH_THEMES` 里，红线要求的是 `theme: mist`——AI 照着写就会把用户
    /// 明确否决过的暖黄底带进草稿。
    #[test]
    fn feishu_hint_never_guides_a_yellowish_theme() {
        let prompt = draft_from_inbox_prompt(
            "---\nsource: feishu-minutes\n---\n\n# 晚间散步\n\n今天边走边想了一件事。",
        );

        let guided: Vec<&str> = prompt
            .match_indices("theme: ")
            .map(|(idx, _)| {
                let rest = &prompt[idx + "theme: ".len()..];
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                    .unwrap_or(rest.len());
                &rest[..end]
            })
            .collect();

        assert!(
            !guided.is_empty(),
            "飞书提示必须仍然引导一个主题，否则这条守卫是恒真的"
        );
        for name in guided {
            assert!(
                !crate::theme::is_yellowish_theme(name),
                "飞书提示引导了被否决的黄色系主题 `{name}`"
            );
        }
    }

    #[test]
    fn write_article_prompt_carries_the_pre_write_brief() {
        let prompt = write_article_prompt("写一篇关于测试的文章");

        assert!(prompt.contains("写一篇关于测试的文章"));
        assert!(prompt.contains("800-2000字"));
        assert!(prompt.contains(crate::ai_brief::PRE_WRITE_BRIEF));
    }

    #[test]
    fn draft_from_inbox_prompt_carries_the_pre_write_brief() {
        let prompt = draft_from_inbox_prompt("原始转写");

        assert!(prompt.contains(crate::ai_brief::PRE_WRITE_BRIEF));
        // 追加不能挤掉既有要求。
        assert!(prompt.contains("必须基于原始素材"));
        assert!(prompt.contains("Inbox 素材"));
    }

    fn brief_test_config() -> Config {
        Config {
            ai_provider: Some("openai".to_owned()),
            ai_model: Some("gpt-4o".to_owned()),
            ai_api_key: Some("test-key".to_owned()),
            ..Config::default()
        }
    }

    /// 真实命令路径必须真的把提示段交给模型，不只是纯函数返回它：
    /// 哪天这条链路自己另拼一份 prompt，旁边的单测照样是绿的。
    #[test]
    fn draft_from_inbox_sends_the_pre_write_brief_to_the_model()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-brief")?;
        let inbox = root.join("Inbox/Feishu/demo.md");
        fs::create_dir_all(inbox.parent().expect("inbox parent"))?;
        fs::write(
            &inbox,
            "---\nsource: feishu-minutes\n---\n\n# 晚间散步\n\n今天边走边想了一件事。",
        )?;

        crate::ai::set_test_ai_response(Some("---\ntitle: 草稿\n---\n\n正文"));
        let output = draft_from_inbox(&root, &brief_test_config(), &inbox)?;
        let prompt = crate::ai::last_test_ai_prompt();
        crate::ai::set_test_ai_response(None);

        let prompt = prompt.expect("真实路径必须经过 call_ai");
        assert!(prompt.contains(crate::ai_brief::PRE_WRITE_BRIEF));
        assert!(prompt.contains("theme: mist"));
        assert!(output.path.exists());

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn write_article_sends_the_pre_write_brief_to_the_model()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("write-brief")?;

        crate::ai::set_test_ai_response(Some("---\ntitle: 草稿\n---\n\n正文"));
        write_article(&root, &brief_test_config(), "写一篇关于测试的文章")?;
        let prompt = crate::ai::last_test_ai_prompt();
        crate::ai::set_test_ai_response(None);

        let prompt = prompt.expect("真实路径必须经过 call_ai");
        assert!(prompt.contains(crate::ai_brief::PRE_WRITE_BRIEF));
        assert!(prompt.contains("800-2000字"));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn draft_from_inbox_message_includes_next_push_command() {
        let draft = PathBuf::from("Articles/drafts/demo.md");

        let message = draft_from_inbox_message(&draft, DraftWriteAction::Created);

        assert_eq!(
            message,
            "draft created\n  Articles/drafts/demo.md\n  next: moonpub push Articles/drafts/demo.md --render"
        );
    }

    #[test]
    fn writing_existing_draft_reuses_same_path() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-reuse")?;
        let created = write_or_update_article_file(&root, "same title", "first")?;

        let rewritten = write_or_update_article_file(&root, "same title", "second")?;

        assert_eq!(created.action, DraftWriteAction::Created);
        assert_eq!(rewritten.action, DraftWriteAction::Updated);
        assert_eq!(rewritten.path, created.path);
        assert_eq!(fs::read_to_string(&created.path)?, "second");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 空回复不许把用户文章清空：跑 `polish_article` 的完整链路（读文件 → 调 AI → 落盘），
    /// 而不是只测那个纯函数。现在这一条由两道闸共同成立：通道出口
    /// `ai::finish_model_output` 先拒，落盘这层再拦住；下面两条分别钉住各自那一层。
    #[test]
    fn a_blank_ai_reply_never_blanks_the_article_file() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("blank-reply-guard")?;
        let article = Path::new("note.md");
        fs::write(root.join(article), "---\ntitle: Note\n---\n\n原文还在")?;
        let cfg = Config {
            ai_provider: Some("deepseek".to_owned()),
            ai_api_key: Some("test-key".to_owned()),
            ..Config::default()
        };

        crate::ai::set_test_ai_response(Some(""));
        let result = polish_article(&root, &cfg, article);
        crate::ai::set_test_ai_response(None);

        let err = result.expect_err("空回复必须失败，不能落盘");
        assert!(err.to_string().contains("nothing was written"), "{err}");
        assert_eq!(
            fs::read_to_string(root.join(article))?,
            "---\ntitle: Note\n---\n\n原文还在"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 第二道闸自己的证据：直接给 `write_article_content` 空与只有空白字符的内容，
    /// 目标文件必须一个字节都没被动过。只测端到端那条的话，这道闸被删掉也没人红。
    #[test]
    fn the_write_gate_refuses_blank_content_without_touching_the_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("write-gate-blank")?;
        let target = root.join("article.md");
        fs::write(&target, "已有正文")?;

        for blank in ["", " ", "\n\t "] {
            let err = write_article_content(&target, blank)
                .err()
                .unwrap_or_else(|| panic!("{blank:?} 不该被写进文件"));
            assert!(err.to_string().contains("nothing was written"), "{err}");
        }
        assert_eq!(fs::read_to_string(&target)?, "已有正文");

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// `draft` 这条落盘不经过 `write_article_content`，而 `write_or_update_article_file`
    /// 在草稿已存在时是 `Updated`——即空回复会把用户写了一半的草稿直接清空。这一条
    /// 钉的是通道出口那道主保证在新的消费路径上仍然成立。
    #[test]
    fn a_blank_ai_reply_never_blanks_an_existing_draft() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("blank-reply-draft")?;
        let inbox = root.join("Inbox/Notes/day.md");
        fs::create_dir_all(inbox.parent().expect("inbox parent"))?;
        fs::write(&inbox, "---\nsource: notes\n---\n\n口述素材")?;
        let draft = root.join("Articles/drafts/day.md");
        fs::create_dir_all(draft.parent().expect("drafts parent"))?;
        fs::write(&draft, "---\ntitle: day\n---\n\n写到一半的草稿")?;
        let cfg = Config {
            ai_provider: Some("deepseek".to_owned()),
            ai_api_key: Some("test-key".to_owned()),
            ..Config::default()
        };

        crate::ai::set_test_ai_response(Some(""));
        let result = draft_from_inbox(&root, &cfg, Path::new("Inbox/Notes/day.md"));
        crate::ai::set_test_ai_response(None);

        let err = result
            .err()
            .unwrap_or_else(|| panic!("空回复必须让 draft 失败，不能覆盖草稿"));
        assert!(err.to_string().contains("nothing was written"), "{err}");
        assert_eq!(
            fs::read_to_string(&draft)?,
            "---\ntitle: day\n---\n\n写到一半的草稿"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn photo_vision_is_written_to_inbox_and_replaces_previous_analysis()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("photo-vision-inbox")?;
        let inbox = root.join("Inbox/Photos/day.md");
        let image = root.join("photos/day/a.jpg");
        fs::create_dir_all(image.parent().expect("image parent"))?;
        fs::write(&image, b"fixture")?;
        fs::create_dir_all(inbox.parent().expect("inbox parent"))?;
        fs::write(&inbox, "---\nsource: photos\n---\n\n# Day\n")?;
        let cfg = Config {
            ai_provider: Some("openai".to_owned()),
            ai_model: Some("gpt-4o".to_owned()),
            ai_api_key: Some("test-key".to_owned()),
            ..Config::default()
        };

        crate::ai::set_test_ai_response(Some("a.jpg：可见一棵树。"));
        add_photo_vision_to_inbox(&cfg, &inbox, std::slice::from_ref(&image))?;
        crate::ai::set_test_ai_response(Some("a.jpg：可见一条步道。"));
        add_photo_vision_to_inbox(&cfg, &inbox, std::slice::from_ref(&image))?;
        crate::ai::set_test_ai_response(None);

        let content = fs::read_to_string(&inbox)?;
        assert!(content.contains("## 图像可见信息（AI，需人工核对）"));
        assert!(content.contains("一条步道"));
        assert!(!content.contains("一棵树"));
        assert_eq!(content.matches("moonpub-photo-vision:start").count(), 1);

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// AI 写作管线的落盘点必须自己写 `ai_generated: true`：声明不能靠模型在回复里自报，
    /// 这些产物随后会被 `xhs-longform` / `publish-all --xhs-longform` 的 AI 门禁读取。
    #[test]
    fn write_article_marks_generated_article_as_ai_generated()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("write-ai-mark")?;

        crate::ai::set_test_ai_response(Some("---\ntitle: 草稿\n---\n\n正文"));
        write_article(&root, &brief_test_config(), "ai-mark-test")?;
        crate::ai::set_test_ai_response(None);

        let saved = fs::read_to_string(root.join("Articles/drafts/ai-mark-test.md"))?;
        assert!(
            crate::article::parse_frontmatter(&saved).ai_generated,
            "write 产物必须有 ai_generated: true: {saved}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn draft_from_inbox_marks_draft_as_ai_generated() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("draft-ai-mark")?;
        let inbox = root.join("Inbox/Feishu/demo.md");
        fs::create_dir_all(inbox.parent().expect("inbox parent"))?;
        fs::write(
            &inbox,
            "---\nsource: feishu-minutes\n---\n\n# 晚间散步\n\n今天边走边想了一件事。",
        )?;

        crate::ai::set_test_ai_response(Some("---\ntitle: 草稿\n---\n\n正文"));
        let output = draft_from_inbox(&root, &brief_test_config(), &inbox)?;
        crate::ai::set_test_ai_response(None);

        let saved = fs::read_to_string(&output.path)?;
        assert!(
            crate::article::parse_frontmatter(&saved).ai_generated,
            "draft-from-inbox 产物必须有 ai_generated: true: {saved}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn polish_article_marks_rewritten_file_as_ai_generated()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("polish-ai-mark")?;
        let article = Path::new("note.md");
        fs::write(
            root.join(article),
            "---\ntitle: Note\ndigest: 摘要\n---\n\n原文",
        )?;

        crate::ai::set_test_ai_response(Some("---\ntitle: Note\ndigest: 摘要\n---\n\n润色后"));
        polish_article(&root, &brief_test_config(), article)?;
        crate::ai::set_test_ai_response(None);

        let saved = fs::read_to_string(root.join(article))?;
        let front = crate::article::parse_frontmatter(&saved);
        assert!(
            front.ai_generated,
            "polish 产物必须有 ai_generated: true: {saved}"
        );
        assert_eq!(front.digest.as_deref(), Some("摘要"));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn expand_article_keeps_original_frontmatter_and_marks_ai_generated()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("expand-ai-mark")?;
        let article = Path::new("note.md");
        fs::write(
            root.join(article),
            "---\ntitle: 书名\ndigest: 摘要\ntags: [读书]\n---\n\n读书笔记",
        )?;

        crate::ai::set_test_ai_response(Some("展开后的正文"));
        expand_article(&root, &brief_test_config(), article)?;
        crate::ai::set_test_ai_response(None);

        let saved = fs::read_to_string(root.join(article))?;
        let front = crate::article::parse_frontmatter(&saved);
        assert_eq!(front.title.as_deref(), Some("书名"));
        assert_eq!(front.digest.as_deref(), Some("摘要"));
        assert_eq!(front.tags, vec!["读书"]);
        assert!(
            front.ai_generated,
            "expand 产物必须有 ai_generated: true: {saved}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn polish_and_expand_suggest_leave_original_untouched() -> Result<(), Box<dyn std::error::Error>>
    {
        use crate::suggest::SUGGESTION_SCHEMA;

        let root = temp_root("suggest-workflow")?;
        let original = "---\ntitle: 书名\ndigest: 摘要\n---\n\n读书笔记\n";
        fs::write(root.join("note.md"), original)?;

        crate::ai::set_test_ai_response(Some("润色后的正文"));
        let out = polish_article_suggest(&root, &brief_test_config(), Path::new("note.md"), true)?;
        crate::ai::set_test_ai_response(None);
        assert!(out.contains(SUGGESTION_SCHEMA));
        assert_eq!(fs::read_to_string(root.join("note.md"))?, original);
        let suggestion = fs::read_to_string(root.join("note.suggestion.md"))?;
        assert!(suggestion.contains("ai_generated: true"));
        assert!(suggestion.contains("suggestion_action: polish"));
        assert!(fs::read_to_string(root.join("note.suggestion.diff"))?.contains("-读书笔记"));

        fs::remove_file(root.join("note.suggestion.md"))?;
        fs::remove_file(root.join("note.suggestion.diff"))?;
        crate::ai::set_test_ai_response(Some("展开后的完整正文"));
        let out = expand_article_suggest(&root, &brief_test_config(), Path::new("note.md"), false)?;
        crate::ai::set_test_ai_response(None);
        assert!(out.contains("suggestion expand (suggestion/v1)"));
        assert_eq!(fs::read_to_string(root.join("note.md"))?, original);
        let expanded = fs::read_to_string(root.join("note.suggestion.md"))?;
        assert!(expanded.contains("digest: 摘要"));
        assert!(expanded.contains("suggestion_action: expand"));
        assert!(expanded.contains("展开后的完整正文"));

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// `ship --ai` 先润色写回再交给 `ship_article`。用 auto-publish 高危词门禁在第一道
    /// 闸拦住后续封面/网络，只断言写回文件已经打好 AI 声明——不触网。
    #[test]
    fn ship_ai_article_writes_ai_mark_before_ship_gate() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("ship-ai-mark")?;
        let articles = root.join("Articles");
        let article = articles.join("drafts/demo.md");
        fs::create_dir_all(article.parent().expect("drafts parent"))?;
        fs::write(&article, "---\ntitle: 原文\n---\n\n原文正文")?;
        let config_path = root.join("moonpub.toml");
        fs::write(
            &config_path,
            "[wechat]\nauto_publish = true\naccount_type = \"verified\"\n",
        )?;

        crate::ai::set_test_ai_response(Some("---\ntitle: 全网第一的 Rust 教程\n---\n\n润色后"));
        let result = ship_ai_article(
            &articles,
            Some(&config_path),
            &brief_test_config(),
            Path::new("drafts/demo.md"),
            None,
        );
        crate::ai::set_test_ai_response(None);

        let err = result.expect_err("auto-publish AI 声明门禁必须拦下");
        assert!(
            matches!(&err, AppError::BuildFailed { step: "ship", .. }),
            "got: {err:?}"
        );
        assert!(
            err.to_string().contains("ai_generated: true"),
            "ship --ai 写回的 AI 声明必须由公众号 AI 门禁消费（且排在文案高危词拒绝之前）: {err}"
        );
        let saved = fs::read_to_string(&article)?;
        assert!(
            crate::article::parse_frontmatter(&saved).ai_generated,
            "ship --ai 写回文件必须有 ai_generated: true: {saved}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// 端到端联动：`write` 生成的文章不做任何手工声明，直接喂给 `xhs-longform`：
    /// 预演报告必须读到 `ai_generated: true` 并给出警告，`--execute` 必须被硬拒。
    #[test]
    fn write_article_output_trips_xhs_longform_ai_gate() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("write-ai-xhs-gate")?;
        let reply = "---\ntitle: 写作复盘\ndigest: 一份可复用的清单\ntags: [AI, 写作]\n---\n\n:::intro\n第一段正文。\n:::\n\n更多正文。";

        crate::ai::set_test_ai_response(Some(reply));
        write_article(&root, &brief_test_config(), "xhs-gate-test")?;
        crate::ai::set_test_ai_response(None);

        let article = root.join("Articles/drafts/xhs-gate-test.md");
        let mut opts = XhsLongformOptions {
            article,
            title: None,
            desc: None,
            tags: None,
            ai_generated: false,
            execute: false,
            headed: false,
            temporary_profile: false,
        };
        let report = run_xhs_longform(&opts).expect("preview report");
        assert!(
            report.ai_generated,
            "frontmatter 声明必须进入 xhs-longform 报告"
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("AI 生成内容") && w.contains("--execute")),
            "预演必须给出 AI 警告: {:?}",
            report.warnings
        );

        opts.execute = true;
        let err = run_xhs_longform(&opts).expect_err("AI 声明必须拒绝 --execute");
        assert!(
            matches!(&err, XhsLongformError::Preflight(message)
                if message.contains("AI 生成内容") && message.contains("--execute")),
            "{err:?}"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }
}
