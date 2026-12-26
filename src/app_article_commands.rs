use std::fs;
use std::path::{Path, PathBuf};

use crate::article::{cover_title, parse_frontmatter, resolve_article_path};
use crate::cards;
use crate::config::Config;
use crate::cover;
use crate::error::AppError;
use crate::preview::{next_step_after_preview, preview_article_with_open, preview_paths};
use crate::protocol::preview_json;
use crate::render::render_article;

pub(crate) struct RenderCommand<'a> {
    pub(crate) article: &'a Path,
    pub(crate) author: Option<&'a str>,
    pub(crate) thumb_media_id: Option<&'a str>,
    pub(crate) humanize: bool,
}

pub(crate) struct CoverCommand<'a> {
    pub(crate) article: &'a Path,
    pub(crate) style: Option<&'a str>,
    pub(crate) screenshot: bool,
    pub(crate) square: bool,
}

pub(crate) struct CoverGalleryCommand<'a> {
    pub(crate) article: &'a Path,
    pub(crate) out: Option<&'a Path>,
    pub(crate) styles: Option<&'a str>,
    pub(crate) cols: Option<u32>,
}

pub(crate) struct CoverSafeZoneCommand<'a> {
    pub(crate) article: &'a Path,
    pub(crate) out: Option<&'a Path>,
}

/// 封面要用的三行文字：主标题、副标题、作者。
///
/// `cover` 与 `cover-gallery` 必须从同一处取：两处各写一套解析，就会出现
/// 「单张封面和样张总览里的标题不一样」——用户据此挑中的风格，落地后文字变了。
struct CoverTexts {
    title: String,
    subtitle: String,
    author: String,
}

fn cover_texts(
    front: &crate::article::Frontmatter,
    md: &str,
    article_path: &Path,
    cfg: &Config,
) -> CoverTexts {
    // 封面文字可独立于公众号标题：title 常带系列前缀且超过 30 字，
    // 直接铺到 900×500 会挤成 4-5 行，与副标题抢空间。
    let title = front
        .cover_title
        .clone()
        .unwrap_or_else(|| cover_title(front, md, article_path));
    CoverTexts {
        title,
        subtitle: cover::resolve_subtitle(front).to_owned(),
        author: front
            .wechat_author
            .as_deref()
            .or(cfg.wechat_author.as_deref())
            .unwrap_or("")
            .to_owned(),
    }
}

pub(crate) fn run_render_command(
    articles_dir: &Path,
    cfg: &Config,
    command: RenderCommand<'_>,
) -> Result<String, AppError> {
    if command.humanize {
        humanize_article_file(articles_dir, command.article)?;
    }

    let resolved_author = command
        .author
        .or(cfg.wechat_author.as_deref())
        .unwrap_or("作者")
        .to_owned();
    let resolved_thumb = command
        .thumb_media_id
        .or(cfg.wechat_thumb_media_id.as_deref())
        .unwrap_or("")
        .to_owned();
    let theme_name = cfg.wechat_theme.as_deref().unwrap_or("default");
    let mut footer_cfg = cfg.footer.clone();
    if footer_cfg.qrcode.is_empty() {
        footer_cfg.qrcode = cfg.qrcode_path.clone().unwrap_or_default();
    }

    render_article(
        articles_dir,
        command.article,
        &resolved_author,
        &resolved_thumb,
        theme_name,
        None,
        &footer_cfg,
    )
}

/// `--square`：用 frontmatter `cover_title`（现成的短标题钩子）出 1080×1080 方卡。
///
/// 短标题问题只提示不拦：字数/标点是可机检的建议，作者可能有意用长一点的表达，
/// 而且方卡生成本身无损——拦下来反而阻塞主封面流程。
fn square_section(
    articles_dir: &Path,
    article_path: &Path,
    front: &crate::article::Frontmatter,
    texts: &CoverTexts,
    cfg: &Config,
    screenshot: bool,
) -> Result<String, AppError> {
    let short_title = front
        .cover_title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| texts.title.clone());
    let mut section = String::new();
    for issue in cover::short_title_issues(&short_title) {
        eprintln!("moonpub: square cover: {issue}");
        section.push_str(&format!("\n  (square: {issue})"));
    }

    cover::write_square_html(
        article_path,
        &short_title,
        &texts.author,
        cover::resolve_cover_tag(front, cfg.brand.cover_tag.as_deref()),
    )?;
    section.push_str(&format!(
        "\n  square html: {}",
        crate::human_path::display_path(articles_dir, &cover::square_html_path(article_path))
    ));

    if screenshot {
        let png = cover::square_png_path(article_path);
        if let Some(message) =
            cover::capture_square_png(&cover::square_html_path(article_path), &png)
        {
            section.push_str(&format!("\n  (square screenshot: {message})"));
        } else {
            section.push_str(&format!(
                "\n  square png:  {}",
                crate::human_path::display_path(articles_dir, &png)
            ));
        }
    }
    Ok(section)
}

/// 封面需要的文章级元信息（系列标签 + 日期），集中一处构造。
fn cover_meta<'a>(front: &'a crate::article::Frontmatter, cfg: &'a Config) -> cover::CoverMeta<'a> {
    cover::CoverMeta {
        tag: cover::resolve_cover_tag(front, cfg.brand.cover_tag.as_deref()),
        date: front.date.as_deref(),
    }
}

pub(crate) fn run_cover_command(
    articles_dir: &Path,
    cfg: &Config,
    command: CoverCommand<'_>,
) -> Result<String, AppError> {
    let article_path = resolve_article_path(articles_dir, command.article);
    let md = fs::read_to_string(&article_path).map_err(|source| AppError::Io {
        path: article_path.clone(),
        source,
    })?;
    let front = parse_frontmatter(&md);
    let texts = cover_texts(&front, &md, &article_path, cfg);
    // 命令行 --style > frontmatter cover_style > theme > editorial；与 ship 共用同一条链，
    // 否则同一篇文章在 `cover` 和 `ship` 下会生成两种风格的封面。
    // 显式写错的名字直接失败：静默回退 editorial 等于换掉用户没选过的配色。
    if let Some(name) = cover::unknown_requested_style(command.style, &front) {
        return Err(cover::unknown_style_error(name));
    }
    let brand_default = cfg.brand.cover_style.as_deref();
    let (style_name, style) =
        cover::resolve_style_with_default(command.style, &front, brand_default);
    // 没点名封面风格时，`theme` 会顺带决定封面；两套名字只是部分重合，
    // 落在封面风格表之外就回落到 `editorial`（暖米褐）。这条提示只在
    // 「用户没选、封面却变黄」时出现，显式 `--style warm` 不啰嗦。
    if let Some(hint) = cover::implicit_yellow_hint(
        cover::style_origin_with_default(command.style, &front, brand_default),
        style_name,
        style,
    ) {
        eprintln!("{hint}");
    }

    if style == cover::CoverStyle::AiArt {
        let provider = cfg
            .ai_provider
            .as_deref()
            .map(|s| s.parse::<crate::ai::AiProvider>())
            .transpose()?
            .unwrap_or_default();
        // 文生图仅 OpenAi 支持（deepseek 等无文生图能力）；
        // 提前拦截，避免误导用户去配置 deepseek 的 key
        if provider != crate::ai::AiProvider::OpenAi {
            return Err(AppError::ImageGenerationProviderUnsupported);
        }
        let api_key = crate::ai::api_key(provider)?;
        let article_text: String = md
            .split_once("---")
            .map(|x| x.1)
            .unwrap_or("")
            .chars()
            .take(500)
            .collect();
        let png_path = cover::generate_ai_cover(
            &article_path,
            &texts.title,
            &texts.subtitle,
            &article_text,
            provider,
            &api_key,
        )?;
        let mut result = format!(
            "AI cover generated\n  png:   {}",
            crate::human_path::display_path(articles_dir, &png_path)
        );
        if command.square {
            result.push_str(&square_section(
                articles_dir,
                &article_path,
                &front,
                &texts,
                cfg,
                command.screenshot,
            )?);
        }
        return Ok(result);
    }

    let artifact = cover::write_cover_html(
        &article_path,
        &texts.title,
        &texts.subtitle,
        &texts.author,
        style,
        &cover_meta(&front, cfg),
    )?;

    let mut result = format!(
        "cover generated\n  {}",
        crate::human_path::display_path(articles_dir, &artifact.html_path)
    );
    if command.screenshot {
        let png = cover::cover_png_path(&article_path);
        if let Some(message) = cover::capture_cover_png(&artifact.html_path, &png) {
            result.push_str(&format!("\n  ({message})"));
        } else {
            result.push_str(&format!(
                "\n  png:   {}",
                crate::human_path::display_path(articles_dir, &png)
            ));
        }
    }
    if command.square {
        result.push_str(&square_section(
            articles_dir,
            &article_path,
            &front,
            &texts,
            cfg,
            command.screenshot,
        )?);
    }
    Ok(result)
}

/// 全部风格渲成一张总览图。
///
/// 与 `cover` 的区别只有一个：**不写文章目录下的任何文件**，除了那张总览图。
/// 挑风格时来回试五次，不该在文章目录里留五份 `.cover.html`。
pub(crate) fn run_cover_gallery_command(
    articles_dir: &Path,
    cfg: &Config,
    command: CoverGalleryCommand<'_>,
    json: bool,
) -> Result<String, AppError> {
    let article_path = resolve_article_path(articles_dir, command.article);
    let md = fs::read_to_string(&article_path).map_err(|source| AppError::Io {
        path: article_path.clone(),
        source,
    })?;
    let front = parse_frontmatter(&md);
    let texts = cover_texts(&front, &md, &article_path, cfg);
    let styles = cover::resolve_gallery_styles(command.styles)?;
    let out_path = command
        .out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cover::gallery_png_path(&article_path));
    let cols = command.cols.unwrap_or(cover::DEFAULT_COLS);

    let total = styles.len();
    let outcome = cover::build_gallery(&cover::GalleryRequest {
        out_path: &out_path,
        title: &texts.title,
        subtitle: &texts.subtitle,
        author: &texts.author,
        tag: cover::resolve_cover_tag(&front, cfg.brand.cover_tag.as_deref()),
        date: front.date.as_deref(),
        styles: &styles,
        cols,
    })?;
    let display = crate::human_path::display_path(articles_dir, &outcome.png);
    Ok(if json {
        cover::gallery_json(&outcome, &display)
    } else {
        cover::gallery_text(&outcome, &display, total)
    })
}

/// 检查现有封面在公众号三种裁切下内容是否越界，并写出带裁切框的预览图。
/// 只读封面、不碰微信 API、不改文章——和 `preflight` 一样是发布前的本地体检。
pub(crate) fn run_cover_safe_zone_command(
    articles_dir: &Path,
    _cfg: &Config,
    command: CoverSafeZoneCommand<'_>,
    json: bool,
) -> Result<String, AppError> {
    let article_path = resolve_article_path(articles_dir, command.article);
    let cover_path = cover::cover_image_path(&article_path).ok_or_else(|| AppError::ImagePrep {
        path: article_path.clone(),
        reason: "文章还没有封面图".to_owned(),
        hint: "先跑 `moonpub cover <article.md> --screenshot` 生成封面，再检查安全区",
    })?;
    let out_path = command
        .out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cover::preview_path(&article_path));
    let report = cover::check_file(&cover_path, &out_path)?;
    let display = crate::human_path::display_path(articles_dir, &report.preview);
    Ok(if json {
        cover::report_json(&report, &display)
    } else {
        cover::report_text(&report, &display)
    })
}

pub(crate) fn run_humanize_command(
    articles_dir: &Path,
    article: &Path,
) -> Result<String, AppError> {
    let article_path = humanize_article_file(articles_dir, article)?;
    Ok(format!(
        "humanized {}",
        crate::human_path::display_path(articles_dir, &article_path)
    ))
}

pub(crate) fn run_cards_command(
    articles_dir: &Path,
    cfg: &Config,
    article: &Path,
    png: bool,
    style: Option<&str>,
    json: bool,
) -> Result<String, AppError> {
    let result = cards::generate_cards(articles_dir, cfg, article, png, style)?;
    if json {
        let payload = serde_json::to_string_pretty(&result)
            .unwrap_or_else(|e| format!("{{\"serialization_error\":\"{e}\"}}"));
        Ok(payload)
    } else {
        Ok(cards::cards_text(&result))
    }
}

pub(crate) fn run_preview_command(
    articles_dir: &Path,
    article: &Path,
    open: bool,
    json: bool,
) -> Result<String, AppError> {
    if json {
        let (article_path, html_path) = preview_paths(articles_dir, article)?;
        // 与文本版共用同一份判断：这里曾经自己拼 `push … --render`，
        // 于是同一条命令，人看到的下一步是 `update-draft`、脚本拿到的是 `push`。
        let next = next_step_after_preview(articles_dir, &article_path)?.command;
        Ok(preview_json(
            articles_dir,
            &article_path,
            &html_path,
            open,
            &next,
        ))
    } else {
        preview_article_with_open(articles_dir, article, open)
    }
}

fn humanize_article_file(articles_dir: &Path, article: &Path) -> Result<PathBuf, AppError> {
    let article_path = resolve_article_path(articles_dir, article);
    let md = fs::read_to_string(&article_path).map_err(|source| AppError::Io {
        path: article_path.clone(),
        source,
    })?;
    let processed = crate::humanize::humanize(&md);
    fs::write(&article_path, &processed).map_err(|source| AppError::Io {
        path: article_path.clone(),
        source,
    })?;
    Ok(article_path)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{run_cards_command, run_humanize_command, run_preview_command};
    use crate::config::Config;
    use crate::test_helpers::{create_file, temp_root};

    #[test]
    fn preview_command_json_reports_paths_without_opening_browser()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("app-preview-json")?;
        let md = root.join("demo.md");
        let html = root.join("demo.html");
        create_file(&md, "---\ntitle: Demo\n---\n正文\n")?;
        create_file(&html, "<p>正文</p>")?;

        let output = run_preview_command(&root, &md, false, true)?;
        let json: Value = serde_json::from_str(&output)?;

        assert_eq!(json["command"], "preview");
        // 与文本版、与 `status` 同一套工作区相对路径。
        assert_eq!(json["article_path"], "demo.md");
        assert_eq!(json["html_path"], "demo.html");
        assert_eq!(json["opened_browser"], false);
        assert_eq!(json["next_command"], "moonpub push demo.md --render");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn humanize_command_writes_processed_article() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("app-humanize")?;
        let md = root.join("demo.md");
        create_file(&md, "在当今社会，赋能创作者是至关重要的事情。")?;

        let output = run_humanize_command(&root, &md)?;
        let rewritten = std::fs::read_to_string(&md)?;

        assert_eq!(output, "humanized demo.md");
        assert!(!rewritten.contains("在当今社会"));
        assert!(rewritten.contains("帮助创作者"));
        assert!(rewritten.contains("关键的事情"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn cards_command_json_generates_machine_readable_artifacts()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("app-cards-json")?;
        let md = root.join("demo.md");
        create_file(
            &md,
            "---\ntitle: Demo\ntheme: geek-black\ntags: [AI, Rust]\n---\n\n# Demo\n\n## 第一张\n\n正文。",
        )?;

        let output = run_cards_command(&root, &Config::default(), &md, false, None, true)?;
        let json: Value = serde_json::from_str(&output)?;

        assert_eq!(json["title"], "Demo");
        assert_eq!(json["theme"], "geek-black");
        assert_eq!(json["accent_color"], "#22C55E");
        // 一节正文 + 封面 = 2 张：`card_count` 与 `--png` 落盘的文件数是同一个口径。
        assert_eq!(json["card_count"], 2);
        // 不加 --png 就不能假装出了图：下游脚本就靠这两个字段判有没有图。
        assert!(
            json["png_paths"].as_array().is_some_and(|v| v.is_empty()),
            "{output}"
        );
        assert!(json["cards_dir"].is_null(), "{output}");
        assert!(root.join("demo.card-plan.md").exists());
        assert!(root.join("demo.publish-copy.md").exists());

        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
